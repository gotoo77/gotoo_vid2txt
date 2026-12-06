# API et MCP

## API Rust aujourd'hui

Le package expose `gotoo_vid2txt::pipeline::Pipeline` et les traits `Acquisition`, `AudioDecoder`, `Transcriber`. L'interface est une alpha non gelée.

## Export de fichier aujourd'hui

- TXT brut.
- JSON `schema_version = 1`, `backend`, `language`, `text`, `segments`, `warnings`.
- Les segments restent vides pour le premier adaptateur Whisper CLI (mode TXT), ne pas inventer les horodatages.

## MCP stdio v0.1 implémenté

Binaire `gotoo-vid2txt-mcp` via le SDK officiel Rust `rmcp`, transport `stdio`,
sur Linux/WSL. Deux outils : `video_info` et `transcribe` ; URL YouTube publiques
uniquement. Contrats typés, schémas, provenance, timestamps absolus, exécution
bornée et filtrage d'intervalles. `transcript_get` reporté : aucun stockage de
session n'est introduit.

Voir [installation, configuration Codex et contrats](mcp.md) et
[preuves et résultats](mcp-validation.md). Les éventuels outils de statut/tâches
asynchrones, autres transports et autres moteurs restent futurs.

Contrat distinct de l'API Rust : JSON Schema versionné avec champs validés, limites et politique d'autorisations. Éviter de transformer les erreurs de sous-processus en chaînes de texte non filtrées destinées au LLM.

## HTTP : après MCP local, si besoin réel

Exposition réseau conditionnée à une authentification, autorisation, protections SSRF, upload quotas, taille de réponse, isolation et journaux sans secrets. On n'ouvre pas de port en v0.1.
