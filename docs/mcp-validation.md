# Vid2txt-MCP v0.1 — rapport de validation

Conception approuvée le 2026-11-28. Branche `feat/vid2txt-mcp-v0.1`.
SHA initial : `32520b1c856dc5079e12ccec8fbf47ff02cbf999`.
Le SHA livré sera indiqué dans le rapport final de session et dans Git ; ce
document fait partie du commit et ne peut pas contenir son propre SHA.

## Périmètre réalisé

Binaire MCP Rust séparé, rmcp 3.12.0, stdio, deux outils typés `video_info` et
`transcribe`. Partage des constructeurs d'acquisition/normalisation/Whisper et
de la sélection/lecture JSON3, sans réécriture du moteur ni de la CLI.
Supervision, garde réseau YouTube limitée, validation stricte et contrats dans
`src/mcp/`. Chemin Whisper JSON additionnel ; CLI TXT inchangée.

Report : `transcript_get`, faute de besoin de stockage de session ; transcription
audio partielle effective ; autres OS pour MCP. Aucun GPE-Agent/FGH, HTTP distant,
base de données, merge, push ou déploiement.

## Référence avant modification

PASS : `cargo fmt --all -- --check`, `cargo check --locked --all-targets`,
`cargo test --locked --all-targets` (27 unitaires, 8 intégration et les deux
benches en mode test), `cargo clippy --locked --all-targets --all-features -- -D warnings`,
`RUSTDOCFLAGS='-D warnings' cargo doc --locked --no-deps`,
`cargo build --locked --release`, les deux scripts QA CLI Linux.
mdBook était absent au début ; version 0.5.2 installée ensuite sous `/tmp`,
sans modification de la configuration active ou du système.

## Preuve MCP déterministe

Les tests Rust lancent le vrai binaire dans des processus avec pipes stdio,
envoient les messages MCP réels et vérifient les réponses et effets de bord.
Les seuls doubles sont les trois exécutables externes. Aucun appel réseau requis.
Le client Python indépendant effectue le même dialogue avec les fixtures.

- `initialize` + `notifications/initialized` : négociation MCP.
- `tools/list` : exactement deux outils, schémas d'entrée stricts et de sortie.
- `tools/call video_info` : durée et pistes, aucune URL signée.
- `tools/call transcribe` : fr/auto/840–1080, segments absolus de fixture
  839000–842000 et 1079000–1081000, provenance manuelle et langue `fr-FR`.
  `selection` 840000–1080000 ; `processed` 0–1177000 ; `partial_inference=false`.

Couverture : sous-titres manuels/automatiques, répétitions légitimes, fallback et modes forcés, langue,
intervalle sans segment, modèle absent, erreurs de dépendances/fournisseur,
JSON/horodatages invalides, URL hostiles, champs inconnus, timeouts, annulation,
EOF, descendants, admission busy, permissions et nettoyage, taille des trames,
stdout, réponse et scratch. Le relais est testé avec de vrais sockets, une cible
locale non contactée et des réponses DNS mixtes refusées.

Une régression du filtre IPv6 détectée par l'essai réel (Google `2001:4860::`)
a été reproduite par un test RED puis corrigée sans autoriser les plages spéciales.
Les refus de quota et messages d'erreur restent filtrés, sans diagnostics bruts.

Revue indépendante : post-traitements FFmpeg implicites de yt-dlp désactivés
(`--fixup never`), invocation historique `cargo run` préservée (`default-run`),
conservation des cues répétés, langue issue de la piste, traduction vérifiée
dans l'URL JSON3 sans l'exposer, délai d'inactivité partagé dans les deux sens,
tolérance aux renommages `.part`, validation stricte des formes JSON3 et refus
des diagnostics connus de catalogue incomplet PO Token. Chaque correction est
couverte par une régression déterministe ; les défauts ont été observés en RED
avant correction. Le client QA ne transforme plus une erreur arbitraire en
BLOCKED et ne peut pas ignorer un échec de `video_info`.

Ruling de revue : les omissions silencieuses inconnues de yt-dlp ne sont pas
détectables sans changer le moteur/extracteur ; l'absence désigne son catalogue
rapporté, et cette limite est explicitement documentée. Cela peut changer la
source utilisée par auto si le fournisseur omet une piste sans diagnostic.
Les exécutables locaux de confiance et la limite Linux/WSL restent les décisions
approuvées. Aucun point de revue mineur n'a été reporté séparément.

## Résultats finaux

**PASS technique déterministe ; BLOCKED pour la transcription YouTube réelle.**
55 tests Rust : 33 unitaires, 12 dialogues stdio, 8 pipeline, 1 compatibilité
`cargo run`, 1 test du client d'acceptation. Aucune modification de lint ou
suppression de test pour obtenir les résultats.

Preuves générées par exécution effective :

- [Dialogue MCP sur fixtures](validation/mcp-fixture-dialogue.json) : PASS,
  initialize/list/call, provenance/langue/bornes et nettoyage vérifiés.
- [Dialogue MCP YouTube réel](validation/mcp-network-dialogue.json) : metadata
  accessible, `tools/call transcribe` fr/auto/840–1080 retourne
  `provider_rate_limited`, `isError: true`. **BLOCKED**, code client 3, nettoyage PASS.
  Aucun transcript réel ni URL signée n'est conservé dans cette preuve.
- [Commandes et résultats des 14 gates](validation/mcp-checks.json) : toutes PASS.

La vidéo réelle est publique, durée 1 177 s, langue originale en, piste française
automatique disponible dans le catalogue yt-dlp. Le refus HTTP 429 empêche de
qualifier la transcription réseau demandée. Aucun retry de contournement, cookie,
token, rotation de client/IP ou changement opportuniste de moteur n'a été ajouté.
Les essais de diagnostic ont corrigé deux prérequis de notre exécution avant
d'attribuer l'échec au fournisseur : yt-dlp `pip --user` ne démarrait pas avec
HOME isolé ; un filtre IPv6 initial trop large refusait des adresses Google
publiques. Essai final sur **binaire release final**, yt-dlp officiel autonome
2026.03.17, proxy contraint et diagnostics filtrés : HTTP 429 confirmé.

| Validation réellement exécutée | Résultat |
|---|---|
| `cargo fmt --all -- --check` | PASS |
| `cargo check --locked --all-targets` | PASS |
| `cargo test --workspace --locked` | PASS, 55 tests |
| `cargo test --locked --all-targets` | PASS, plus benches en mode test |
| `cargo clippy --workspace --all-targets -- -D warnings` | PASS |
| `cargo clippy --locked --all-targets --all-features -- -D warnings` | PASS |
| `RUSTDOCFLAGS='-D warnings' cargo doc --locked --no-deps` | PASS |
| `cargo build --locked --release` | PASS, deux binaires |
| `bash scripts/qa_cli_linux.sh "$PWD/target/release/gotoo-vid2txt"` | PASS, 18 contrôles historiques |
| `bash scripts/qa_captions_linux.sh "$PWD/target/release/gotoo-vid2txt"` | PASS, 5 contrôles historiques |
| `python3 scripts/qa_mcp.py --binary target/release/gotoo-vid2txt-mcp --proof /tmp/vid2txt-mcp-final-fixture-proof.json` | PASS |
| `/tmp/vid2txt-tools/bin/mdbook build` (0.5.2) | PASS |
| `cargo bench --locked --bench serialization --bench config` | PASS, microbenchmarks seulement |
| `git diff --check` | PASS |
| Configuration Codex CLI 0.172.0 via `-c` + `mcp get --json` | PASS, chemin/args/timeout, aucune config active modifiée |
| FFmpeg 4.4.2 réel, M4A synthétique 0,2 s → WAV PCM16 mono 16 kHz avec les restrictions du MCP | PASS |
| `python3 scripts/qa_mcp.py --binary target/release/gotoo-vid2txt-mcp --network --yt-dlp-bin /tmp/vid2txt-tools/yt-dlp --proof /tmp/vid2txt-mcp-final-network-proof.json` | BLOCKED, HTTP 429, cleanup PASS |
| Whisper réel / smoke JSON / qualité d'inférence | NOT RUN, exécutable absent et aucun modèle configuré |
| Windows/macOS natifs, compilateur exact Rust 1.88 | NOT RUN, environnements absents |
| Audit complet des dépendances et benchmarks d'inférence | NOT RUN, hors qualification de ce prototype |

Des états RED de développement (nouveau binaire absent, défauts reproduits par
les régressions de revue), un échec de formatage et un placement de module de test
refusé par Clippy ont été corrigés avant cette série finale. Les diagnostics et
essais intermédiaires ne sont pas présentés comme des validations réussies.
La CI distante n'a pas été exécutée : branche non poussée. Les commandes locales
de ses gates Linux ont été exécutées, et l'appel au client MCP déterministe est
ajouté à la CI sans test réseau implicite.

## Reproduction

Voir [installation et procédure complète](mcp.md). Exécuter les tests
déterministes en premier ; lancer le mode `--network` séparément et conserver son
code de sortie. Un refus fournisseur ne constitue pas un PASS de transcription.

## Limites non qualifiées

- Whisper réel absent dans cet environnement : qualité d'inférence et smoke
  Whisper JSON réel non exécutés. La couverture actuelle utilise un double fidèle
  au contrat JSON officiel, avec offsets et langue détectée.
- Pas de campagne matérielle Windows/macOS, WER/RTF, RAM/GPU, audit complet des
  dépendances ou durcissement contre exécutables locaux compromis.
- La compatibilité MSRV des versions déclarées est examinée ; compilateur 1.88
  non installé, donc compilation exacte avec 1.88 non exécutée.
- Quota scratch échantillonné, possible dépassement transitoire ; le plafond
  par fichier enfant et le budget réseau sont contraignants. Détails des limites
  et de la frontière de confiance dans [la documentation sécurité MCP](mcp.md).

## Fichiers modifiés ou ajoutés

- `.github/workflows/ci.yml`
- `Cargo.lock`
- `Cargo.toml`
- `README.md`
- `docs/SUMMARY.md`
- `docs/architecture.md`
- `docs/integration.md`
- `docs/mcp-design.md`
- `docs/mcp-plan.md`
- `docs/mcp-validation.md`
- `docs/mcp.md`
- `docs/security.md`
- `docs/validation/mcp-checks.json`
- `docs/validation/mcp-fixture-dialogue.json`
- `docs/validation/mcp-network-dialogue.json`
- `scripts/qa_mcp.py`
- `src/acquisition/ytdlp.rs`
- `src/audio/ffmpeg.rs`
- `src/bin/gotoo-vid2txt-mcp.rs`
- `src/domain.rs`
- `src/lib.rs`
- `src/mcp/contract.rs`
- `src/mcp/egress.rs`
- `src/mcp/engine.rs`
- `src/mcp/mod.rs`
- `src/mcp/process.rs`
- `src/transcription/whisper_cpp.rs`
- `src/youtube_captions.rs`
- `tests/cli.rs`
- `tests/fixtures/mcp/failing_server.py`
- `tests/fixtures/mcp/tool.py`
- `tests/mcp_stdio.rs`
- `tests/qa_client.rs`
