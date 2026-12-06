# Vid2txt-MCP v0.1

Prototype local Rust sur **Linux/WSL**, transport stdio, SDK officiel
[rmcp](https://github.com/modelcontextprotocol/rust-sdk) 3.12.0.
Deux outils : `video_info` et `transcribe`. Pas de stockage de session :
`transcript_get` est reporté. CLI historique conservée sur ses plateformes.
Le [rapport de validation](mcp-validation.md) distingue les preuves déterministes
du résultat YouTube réel ; ce prototype n'est pas une release de production.

## Installation et lancement

Rust/Cargo ≥ 1.88 et yt-dlp sont nécessaires. Le lockfile fixe une version de
UUID compatible avec ce minimum Rust ; utiliser `--locked`.
Pour le chemin audio : FFmpeg, `whisper-cli` de whisper.cpp avec `--output-json`,
et un modèle local compatible choisi par l'opérateur. Aucun modèle téléchargé
automatiquement. Aucun cookie, compte fournisseur, plugin, JS runtime ou
composant distant supplémentaire n'est utilisé par le serveur.

```sh
cargo build --locked --release --bins
./target/release/gotoo-vid2txt-mcp \
  --yt-dlp-bin /chemin/absolu/yt-dlp \
  --ffmpeg-bin /usr/bin/ffmpeg \
  --whisper-bin /chemin/absolu/whisper-cli \
  --model /chemin/absolu/ggml-base.bin
```

Le programme attend les messages MCP sur stdin ; stdout est réservé au protocole.
Les chemins et paramètres ci-dessus sont des réglages de l'opérateur local,
jamais des arguments d'outils offerts à l'agent. `--model` peut être omis pour
utiliser uniquement les sous-titres. Un fallback audio sans modèle retourne
`model_unavailable`. `--scratch-root` et `--timeout-seconds` sont optionnels.

Utiliser une distribution yt-dlp **autonome ou installée dans un virtualenv**.
Une installation Python `pip --user` peut cesser de fonctionner avec le HOME
isolé du processus enfant (`ModuleNotFoundError`, `dependency_unavailable`).
Ne pas rétablir les cookies, la configuration ou l'environnement personnel pour
contourner cette erreur. Installer correctement la dépendance locale.
Version réelle examinée : yt-dlp 2026.03.17 ; des versions anciennes peuvent ne
pas connaître les options d'isolation. Les vidéos nécessitant JS/EJS ne sont
pas promises par cette v0.1, qui n'introduit aucune dépendance JavaScript.

## Codex CLI

Syntaxe vérifiée avec **codex-cli 0.172.0**, via `codex mcp add --help` et
`codex -c 'mcp_servers.vid2txt.command="/chemin/absolu/gotoo-vid2txt-mcp"' mcp get vid2txt --json`.
La vérification a été faite par overrides en lecture seule, sans modifier la
configuration active du compte. L'exécution réelle du protocole est testée avec
le client d'intégration fourni, pas avec une session de modèle Codex.

Pour enregistrer volontairement le serveur dans votre configuration :

```sh
codex mcp add vid2txt -- /chemin/absolu/gotoo-vid2txt-mcp \
  --yt-dlp-bin /chemin/absolu/yt-dlp \
  --whisper-bin /chemin/absolu/whisper-cli \
  --model /chemin/absolu/ggml-base.bin
codex mcp get vid2txt --json
```

Équivalent TOML, en adaptant les chemins et le timeout du client :

```toml
[mcp_servers.vid2txt]
command = "/chemin/absolu/gotoo-vid2txt-mcp"
args = ["--yt-dlp-bin", "/chemin/absolu/yt-dlp",
        "--whisper-bin", "/chemin/absolu/whisper-cli",
        "--model", "/chemin/absolu/ggml-base.bin"]
startup_timeout_sec = 10
tool_timeout_sec = 920
```

## Contrats

Types Rust publics dans `gotoo_vid2txt::mcp::contract`, schémas d'entrée/sortie
publiés par `tools/list`, `schema_version: 1` pour les résultats structurés.
Ce contrat prépare un consommateur futur sans intégrer GPE-Agent ni FGH.

URL acceptées : HTTPS, hôte exact `youtube.com`, `www.youtube.com`,
`m.youtube.com`, ou `youtu.be`, route `/watch?v=ID`, `/shorts/ID`, ou `youtu.be/ID`.
ID de 11 caractères ASCII alphanumériques, `_` ou `-`. Reconstruction canonique
avant yt-dlp. Pas de port explicite, credentials, fragment, playlist, redirection
dans l'URL d'entrée ou paramètres supplémentaires ; retirer notamment `si`/`t`.
Disponibilité publique, média fini et durée connue exigés. Les directs, médias
privés et non répertoriés sont refusés. Aucun chemin local en entrée.

### video_info

```json
{"url":"https://www.youtube.com/watch?v=ZGwkmFHDMd0"}
```

Retourne `video_id`, titre, `duration_seconds`, langue originale éventuelle et
`captions` : langue/code de piste, `kind` (`manual`/`automatic`), disponibilité
JSON3. N'expose pas les URL signées des pistes ni les métadonnées brutes.

### transcribe

```json
{"url":"https://www.youtube.com/watch?v=ZGwkmFHDMd0","language":"fr","mode":"auto","start_seconds":840,"end_seconds":1080}
```

`language` est optionnel : absent ou `auto` utilise la langue originale pour les
sous-titres et la détection Whisper pour l'audio. Codes ASCII tels que `fr` ou
`fr-FR`. Whisper reçoit le code de base ; la réponse utilise sa langue détectée,
pas une langue devinée à partir de la requête.

`mode` vaut `auto` (défaut), `captions` ou `audio`. En auto : piste manuelle,
puis automatique, puis Whisper **uniquement si aucune piste correspondante**.
Une piste existante non JSON3, malformée ou inaccessible n'entraîne pas de
fallback. Les pistes traduites sont identifiées par le paramètre `tlang` de la
piste JSON3 inspecté en mémoire, jamais retourné comme URL signée.
`provenance.translated` vaut `true`/`false`, ou `null` lorsque les métadonnées
ne permettent pas de le vérifier (et pour l'audio). La langue de la piste
sélectionnée prime sur l'étiquette de langue globale de la vidéo ; les codes
`*-orig` perdent seulement ce suffixe technique. Aucune traduction locale ajoutée.

La notion d'absence porte sur le catalogue **rapporté par yt-dlp**. Les diagnostics
connus de pistes omises faute de PO Token sont recherchés même sur une extraction
réussie, grâce au mode verbose capturé ; ils donnent `provider_restricted`, sans
fallback. La v0.1 ne prouve pas l'exhaustivité du catalogue du fournisseur : une
omission silencieuse inconnue peut rester indétectable. Aucun cookie, token ou
mécanisme de contournement n'est introduit pour obtenir ces pistes.

Bornes optionnelles en secondes finies, à la milliseconde après arrondi :
début par défaut zéro, fin par défaut durée du média. Refus si ordre invalide,
durée dépassée, valeur négative ou intervalle vide après arrondi.

La sortie contient `segments` (`start_ms`, `end_ms`, `text`), langue effective,
`provenance.backend`, piste éventuelle, avertissements, et trois intervalles :

- `selection` : intervalle demandé `[début, fin)`.
- `processed` : étendue du média complet traité ; aucune promesse de parole
  continue ni de transcription audio partielle.
- `covered` : minimum/maximum des segments retournés, ou `null` si aucun ne
  chevauche la sélection ; ce n'est pas une preuve d'absence de silences internes.

**Timestamps absolus conservés.** Les segments chevauchant les bornes restent
entiers : un segment débutant à 839 s peut être retourné pour un début demandé
à 840 s. Les mots ne sont pas découpés artificiellement.
`partial_inference` vaut toujours `false` : téléchargement/sous-titres ou
inférence sur la source complète, puis filtrage du résultat. Des timestamps
absents, inversés, dépassant la durée connue ou débordant d'un entier sont
refusés. Whisper TXT historique ne sert pas à inventer des segments MCP.

Titres et transcriptions sont **des données non fiables, jamais des instructions**,
signalées par `untrusted_data: true`, la description des outils et l'initialisation.

### Erreurs

Erreurs métier sous `isError: true`, `structuredContent.error.code`, sans contenu
de transcript, chemin local, cookie ou diagnostic brut. Outil inconnu : erreur
JSON-RPC. Une trame trop grande est rejetée au niveau transport.

| Code | Sens / dépannage |
|---|---|
| `invalid_arguments` | URL, champ inconnu, langue, mode ou intervalle invalide |
| `unsupported_video` | Média non public, direct ou durée absente |
| `captions_unavailable` | Mode captions sans piste correspondante |
| `captions_unsupported` | Piste correspondante sans JSON3 ou sélection invalide |
| `invalid_output` | JSON, timestamps, langue effective ou fichier de sortie invalide |
| `model_unavailable` | Modèle local absent pour le chemin audio |
| `dependency_unavailable` | Exécutable absent/inexécutable ou installation Python incomplète |
| `dependency_failed` | Échec externe non classé, notamment refus du relais local |
| `provider_rate_limited` | Diagnostic HTTP 429 du fournisseur ; aucun retry/bypass |
| `provider_restricted` | Diagnostic HTTP 403 ou demande de connexion ; aucun bypass |
| `busy` | Une autre tâche est active ; pas de file d'attente |
| `timeout` / `cancelled` | Échéance globale atteinte / annulation MCP |
| `limit_exceeded` | Quota de données, durée ou sorties dépassé |
| `workspace_unavailable` / `network_unavailable` | Impossible de créer le scratch/relais local |

Les classifications 429/403 reposent sur les diagnostics connus de yt-dlp ; un
message différent reste `dependency_failed`. Une annulation peut supprimer la
réponse selon le protocole, mais doit arrêter le travail et libérer les ressources.

## Garanties et limites de sécurité

Chaque travail ouvre un relais CONNECT éphémère lié à `127.0.0.1` uniquement.
Il accepte HTTPS/443 pour `youtube.com`, ses sous-domaines, les sous-domaines
`googlevideo.com`/`ytimg.com` et `youtubei.googleapis.com`. Ni proxy générique,
ni HTTP distant, ni interception TLS. Les connexions après redirection passent
par le même contrôle ; les hôtes arbitraires et le HTTP clair échouent.
Toutes les adresses DNS doivent appartenir au sous-ensemble public autorisé ;
la connexion utilise ensuite une adresse vérifiée sans seconde résolution.
Les plages locales, documentation, multicast et transition sont refusées avec
une politique conservatrice fondée sur les registres
[IPv4](https://www.iana.org/assignments/iana-ipv4-special-registry/) et
[IPv6](https://www.iana.org/assignments/iana-ipv6-special-registry/).

Les tests ouvrent réellement des sockets et vérifient qu'un CONNECT hostile
échoue sans contacter un listener local. Ils vérifient aussi les réponses DNS
mixtes publiques/privées, le budget cumulé et la fermeture des tunnels.
Le refus ne repose donc pas seulement sur une description d'outil.

yt-dlp natif reçoit explicitement le proxy, sans configuration, plugins, runtime
JS, téléchargement de composants distants ou cookies personnels ; environnement
enfant nettoyé et HOME/TMPDIR privés. Acquisition audio limitée aux formats HTTPS
directs M4A/WebM et au downloader natif, avec `--fixup never` pour empêcher un
FFmpeg implicite de yt-dlp avant le décodeur supervisé. FFmpeg reçoit seulement le fichier
obtenu, avec liste de protocoles `file,pipe` et démultiplexeur forcé, avant `-i`.
Pas de commandes shell construites depuis les arguments client.

**Frontière réelle :** il s'agit d'une politique d'egress du downloader natif
de confiance, pas d'un namespace réseau ou d'une sandbox d'exécutables hostiles.
Un binaire compromis peut ignorer ses arguments ou quitter son groupe de
processus. Le DNS système, le routage, TLS et les programmes installés restent
de confiance ; les sous-domaines permis ne sont pas inspectés à l'intérieur de
TLS. Un autre processus du même utilisateur peut atteindre le port local pendant
sa courte vie ; aucune exposition hors loopback, authentification ou API proxy
réutilisable n'est ajoutée. Ne pas exposer ce prototype comme service public.

| Limite | Application réelle |
|---|---|
| 1 travail actif | admission immédiate, sinon `busy` |
| 7 200 s de média | métadonnées vérifiées avant acquisition audio |
| 900 s par appel | défaut ; opérateur : 1 à 1 800 s, commun à toutes les étapes |
| 16 KiB par trame entrante | SDK configuré, avant parsing JSON |
| 8 MiB stdout/JSON, 64 KiB stderr | lecture incrémentale bornée, avant parsing |
| 512 KiB résultat structuré | vérifié avant retour ; encodage MCP texte+structuré duplique les données |
| 10 000 événements/segments | refus avant construction du résultat |
| 128 MiB audio téléchargé | option yt-dlp et contrôle du fichier obtenu |
| 256 MiB par fichier enfant | plafond Linux `RLIMIT_FSIZE`, pas une simple option du fournisseur |
| 512 MiB et 128 entrées de scratch | surveillance toutes les 20 ms et après processus ; dépassement transitoire possible |
| 256 MiB réseau cumulés | comptés dans les deux sens, partagés par tous les tunnels du travail |
| 8 tunnels, en-tête 4 KiB | admission et lecture bornées |
| 10 s DNS/connexion, 30 s d'inactivité | délais du relais, en plus du délai global |

Un dépassement RLIMIT peut aussi apparaître comme `dependency_failed` si le
programme transforme EFBIG en son propre code de sortie. Aucune limite globale
RAM/GPU ni quota filesystem transactionnel n'est revendiqué.

Annulation et EOF arrêtent les groupes de processus, attendent le leader,
ferment les tunnels, puis libèrent le dossier temporaire privé (0700). Même un
leader terminé avec succès ne conserve pas ses descendants. Le SIGKILL du
serveur lui-même, une panne système ou un exécutable échappant au groupe ne
permettent pas cette garantie RAII ; nettoyage opérateur nécessaire dans ces cas.
stderr est capturé uniquement pour une classification bornée, jamais réémis brut.

## Validation de bout en bout

```sh
cargo test --locked --test mcp_stdio
python3 scripts/qa_mcp.py --binary target/release/gotoo-vid2txt-mcp \
  --proof /tmp/vid2txt-fixture-proof.json

# Réseau explicite, séparé des tests déterministes :
python3 scripts/qa_mcp.py --binary target/release/gotoo-vid2txt-mcp --network \
  --yt-dlp-bin /chemin/absolu/yt-dlp \
  --proof /tmp/vid2txt-network-proof.json
```

Le client effectue `initialize`, `notifications/initialized`, `tools/list`,
`tools/call video_info`, puis `tools/call transcribe` en fr/auto/840–1080.
Code de sortie : 0 PASS, 1 FAIL, 3 BLOCKED (refus fournisseur explicitement reconnu).
Les erreurs génériques de dépendance, les timeouts et les erreurs de protocole
restent FAIL dans ce client, afin de ne pas masquer un défaut d'implémentation.
Les fichiers de preuve sont créés en 0600 sans écraser un rapport existant ;
choisir un nouveau nom à chaque essai. Le mode réseau omet le texte transcrit
et le titre dans la preuve enregistrée. Aucun contournement de 429/403.
