//! Experimental OpenCLI 0.1 projection for the CLI UI lab.
use clap::{Arg, ArgAction, Command};
use serde_json::{json, Value};
use std::io::{self, Write};

fn presentation(arg: &Arg) -> crate::Result<Value> {
    let id = arg.get_id().as_str();
    // Policy is deliberately explicit: a new argument requires classification,
    // but no new HTML control. Paths remain local CLI configuration.
    let group = match id {
        "input" | "language" | "transcript_source" => "primary",
        "source" | "audio" | "transcriber" | "exporter" | "force" | "dry_run" => "advanced",
        "config" | "model" | "yt_dlp_bin" | "ffmpeg_bin" | "whisper_bin" | "output"
        | "audio_out" => "local",
        _ => return Err(format!("unclassified CLI argument: {id}").into()),
    };
    let defaults: Vec<_> = arg
        .get_default_values()
        .iter()
        .map(|value| value.to_string_lossy())
        .collect();
    Ok(json!([{
        "name": "gpe.cli-ui",
        "value": {
            "id": id,
            "group": group,
            "defaults": defaults
        }
    }]))
}

fn argument(arg: &Arg, name: &str) -> Value {
    let values: Vec<_> = arg
        .get_possible_values()
        .iter()
        .map(|value| value.get_name().to_owned())
        .collect();
    json!({
        "name": name,
        "required": arg.is_required_set(),
        "arity": {"minimum": 1, "maximum": 1},
        "description": arg.get_help().map(ToString::to_string).unwrap_or_default(),
        "acceptedValues": values
    })
}

fn describe_command(command: &Command) -> crate::Result<Value> {
    let mut positionals = Vec::new();
    let mut options = Vec::new();
    for arg in command.get_arguments() {
        if matches!(arg.get_id().as_str(), "help" | "version") {
            continue;
        }
        let metadata = presentation(arg)?;
        let range = arg.get_num_args().ok_or("unbuilt clap argument")?;
        let scalar = matches!(arg.get_action(), ArgAction::Set)
            && range.min_values() == 1
            && range.max_values() == 1;
        let switch = matches!(arg.get_action(), ArgAction::SetTrue) && range.max_values() == 0;
        if !scalar && !switch {
            return Err(format!("unsupported CLI argument shape: {}", arg.get_id()).into());
        }
        if let Some(index) = arg.get_index() {
            if !scalar {
                return Err("unsupported positional argument".into());
            }
            let mut item = argument(arg, arg.get_id().as_str());
            item["metadata"] = metadata;
            positionals.push((index, item));
        } else {
            let long = arg.get_long().ok_or("short-only option unsupported")?;
            let aliases: Vec<_> = arg
                .get_all_aliases()
                .unwrap_or_default()
                .into_iter()
                .map(|alias| format!("--{alias}"))
                .chain(arg.get_short().map(|short| format!("-{short}")))
                .collect();
            let arguments = if scalar {
                vec![argument(arg, arg.get_id().as_str())]
            } else {
                Vec::new()
            };
            options.push(json!({
                "name": format!("--{long}"),
                "required": arg.is_required_set(),
                "aliases": aliases,
                "description": arg.get_help().map(ToString::to_string).unwrap_or_default(),
                "arguments": arguments,
                "metadata": metadata
            }));
        }
    }
    positionals.sort_by_key(|(index, _)| *index);
    let arguments: Vec<_> = positionals.into_iter().map(|(_, item)| item).collect();
    let commands = command
        .get_subcommands()
        .filter(|child| !matches!(child.get_name(), "help" | "schema"))
        .map(describe_command)
        .collect::<crate::Result<Vec<_>>>()?;
    let rules = if command.get_name() == "transcribe" {
        json!([{
            "when": {"field": "--transcript-source", "equals": "youtube"},
            "forbid": ["--audio-out"],
            "message": "Le mode sous-titres seuls est incompatible avec un export WAV."
        }])
    } else {
        json!([])
    };
    Ok(json!({
        "name": command.get_name(),
        "description": command.get_about().map(ToString::to_string).unwrap_or_default(),
        "arguments": arguments,
        "options": options,
        "commands": commands,
        "metadata": [{"name": "gpe.cli-ui", "value": {"rules": rules}}]
    }))
}

pub(super) fn describe(mut command: Command) -> crate::Result<Value> {
    command.build();
    Ok(json!({
        "opencli": "0.1.0",
        "info": {
            "title": command.get_name(),
            "version": env!("CARGO_PKG_VERSION")
        },
        "conventions": {"groupOptions": true, "optionArgumentSeparator": " "},
        "command": describe_command(&command)?
    }))
}

pub(super) fn print(command: Command) -> crate::Result<()> {
    let mut stdout = io::stdout().lock();
    serde_json::to_writer_pretty(&mut stdout, &describe(command)?)?;
    writeln!(stdout)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Cli;
    use clap::CommandFactory;

    #[test]
    fn actual_cli_surface_is_classified_and_reflected() {
        let schema = describe(Cli::command()).unwrap();
        let commands = schema["command"]["commands"].as_array().unwrap();
        let mut cli = Cli::command();
        cli.build();
        for cmd in cli
            .get_subcommands()
            .filter(|cmd| !matches!(cmd.get_name(), "schema" | "help"))
        {
            let entry = commands
                .iter()
                .find(|v| v["name"] == cmd.get_name())
                .unwrap();
            let count = cmd
                .get_arguments()
                .filter(|arg| !matches!(arg.get_id().as_str(), "help" | "version"))
                .count();
            assert_eq!(
                entry["arguments"].as_array().unwrap().len()
                    + entry["options"].as_array().unwrap().len(),
                count
            );
        }
        let transcribe = commands.iter().find(|v| v["name"] == "transcribe").unwrap();
        let options = transcribe["options"].as_array().unwrap();
        let format = options.iter().find(|v| v["name"] == "--exporter").unwrap();
        assert_eq!(
            format["arguments"][0]["acceptedValues"],
            json!(["txt", "json"])
        );
        assert_eq!(format["aliases"], json!(["--format"]));
        let language = options.iter().find(|v| v["name"] == "--language").unwrap();
        assert_eq!(
            language["metadata"][0]["value"]["defaults"],
            json!(["auto"])
        );
    }

    #[test]
    fn new_unclassified_argument_fails_closed() {
        let cli = Command::new("example").arg(Arg::new("unknown").long("unknown"));
        assert!(describe(cli).is_err());
    }
}
