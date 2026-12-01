# WEB-P0.1 - interface Web locale (candidat)

Linux/WSL uniquement. Le navigateur communique avec un serveur Axum lié à
`127.0.0.1:8780`. Les ressources HTML/CSS/JS sont embarquées dans le binaire.
Le serveur réutilise la CLI existante, via argv sans shell, et ne modifie ni
le pipeline ni le serveur MCP. Compiler les deux binaires :

```sh
cargo build --locked --release --bins
./target/release/gotoo-vid2txt-web \
  --yt-dlp-bin "$HOME/.local/bin/yt-dlp-vid2txt" \
  --whisper-bin "$HOME/dev/whisper.cpp/build-cuda/bin/whisper-cli" \
  --model "$HOME/dev/whisper.cpp/models/ggml-small.bin"
```

Ouvrir http://127.0.0.1:8780 depuis le navigateur (WSL : vérifier le forwarding
localhost Windows). `--config`, `--ffmpeg-bin` et `--cli-bin` sont également
acceptés. Par défaut, la CLI est recherchée à côté du binaire Web.
Les chemins sont fournis au lancement et non par le navigateur. Les modes
sont Whisper (défaut Web), Auto et sous-titres seuls ; l'export est TXT.

## Contrat et limites

- URL HTTPS YouTube watch, shorts et youtu.be ; canonicalisation en watch
  avec un identifiant vidéo de onze caractères. Pas de fichiers locaux ni
  d'URL arbitraires. Pas d'options CLI contrôlées par l'utilisateur Web.
- Un traitement à la fois ; état en mémoire, dernier résultat uniquement.
  Rafraîchissement HTTP et indicateur indéterminé, aucun faux pourcentage.
- Résultat privé dans un répertoire temporaire, lecture bornée à 4 Mio.
  Copie dans le navigateur ou téléchargement explicite. Pas d'historique.
- Host et Origin POST stricts, pas de CORS, CSP, cache interdit. Pas de
  service public ni d'accès LAN ; un autre processus local peut utiliser
  l'API. Pas d'authentification multi-utilisateur.
- Timeout global de 30 min, arrêt du groupe de processus en fin de job,
  timeout ou abandon du runtime. Pas de bouton d'annulation dans P0.1.
- Les diagnostics bruts de la CLI ne sont pas publiés. Les erreurs Web
  sont synthétiques ; utiliser la CLI/doctor pour le diagnostic détaillé.
- Les limites de la CLI restent applicables : pas de quota strict de
  téléchargement/disque, pas de sandbox, pas de garantie contre les
  descendants qui quittent le groupe. Ne pas exposer via proxy, tunnel ou
  bind public. N'utiliser que des médias auxquels l'opérateur a accès.
- Le modèle/GPU configurés ne constituent pas une preuve de l'utilisation
  effective de CUDA ; ne pas afficher de badge GPU sans mesure.

## Qualification

Exécuter les validations habituelles avec le lockfile actualisé et :

```sh
cargo build --locked --release --bins
python3 scripts/qa_web.py --binary target/release/gotoo-vid2txt-web
```

Le smoke test utilise une CLI factice. Il vérifie démarrage, assets, contrat
HTTP, restrictions d'origine, entrées invalides, concurrence, résultat et
échec/reprise. Le test réel WSL avec navigateur Windows et Whisper CUDA
reste une validation manuelle séparée. Ne pas déclarer la phase terminée
avant ces validations.
