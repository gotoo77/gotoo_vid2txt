# WEB-P0.2 + WEB-CACHE-P0.1 - interface Web locale (candidat)

Linux/WSL uniquement. Le navigateur communique avec un serveur Axum lié à
`127.0.0.1:8780`. Les ressources HTML/CSS/JS sont embarquées dans le binaire.
Le serveur réutilise la CLI existante, via argv sans shell. Le pipeline émet
des événements d'étapes uniquement sur opt-in Web ; MCP est inchangé.
Compiler les deux binaires :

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
- Un traitement à la fois ; état courant en mémoire.
  Rafraîchissement HTTP toutes les 600 ms en cours de job, chronomètre,
  historique des étapes, durée et dernière progression observée.
  L'opt-in `GOTOO_VID2TXT_WEB_EVENTS=1` est injecté par le serveur dans
  la CLI ; celle-ci émet des marqueurs fermés et active `--print-progress`
  sur whisper.cpp. Le pourcentage provient uniquement du callback Whisper.
  Sans événement mesurable, la progression est indéterminée.
  CUDA n'est affiché que sur le diagnostic précis du backend ; aucune
  supposition à partir du matériel installé. Une absence d'événements
  pendant 30 s est signalée, sans affirmer que le processus est bloqué.
- Résultat privé dans un répertoire temporaire, lecture bornée à 4 Mio.
  Copie dans le navigateur ou téléchargement explicite. Cache persistant
  local, pas encore de bibliothèque ni de cache partagé CLI/MCP.
- Host et Origin POST stricts, pas de CORS, CSP, cache interdit. Pas de
  service public ni d'accès LAN ; un autre processus local peut utiliser
  l'API. Pas d'authentification multi-utilisateur.
- Timeout global de 30 min, arrêt du groupe de processus en fin de job,
  timeout ou abandon du runtime. Annulation POST avec identifiant de job,
  nettoyage du groupe avant libération du slot. Le TMPDIR du sous-processus
  est situé dans l'espace temporaire privé du Web pour éviter les fichiers
  de travail orphelins après annulation. Le groupe de processus n'est pas
  une isolation cgroup et ne couvre pas les descendants qui s'en échappent.
- Les diagnostics bruts de la CLI ne sont ni publiés ni stockés. Le flux
  stderr est drainé avec un tampon de ligne borné, seules les valeurs
  reconnues sont exposées. Les erreurs Web indiquent la dernière étape
  observée ; utiliser la CLI/doctor pour le diagnostic détaillé.
- Les limites de la CLI restent applicables : pas de quota strict de
  téléchargement/disque, pas de sandbox, pas de garantie contre les
  descendants qui quittent le groupe. Ne pas exposer via proxy, tunnel ou
  bind public. N'utiliser que des médias auxquels l'opérateur a accès.
- Le modèle/GPU configurés ne constituent pas une preuve de l'utilisation
  effective de CUDA. Le diagnostic d'initialisation CUDA confirme le backend,
  pas le débit, l'utilisation instantanée du GPU ni le modèle de carte.
  Le protocole est destiné à une CLI et des outils locaux de confiance.

## Cache persistant (Web uniquement)

Par défaut : `$XDG_CACHE_HOME/gotoo-vid2txt/web-v1` ou
`~/.cache/gotoo-vid2txt/web-v1`. Override opérateur : `--cache-dir`.
Répertoire privé 0700, fichiers JSON 0600, publication atomique. Utiliser
un chemin local de confiance. Les résultats restent sur disque jusqu'à
suppression par l'opérateur ; pas de quota/éviction automatique en P0.1.

La clé SHA-256 couvre l'URL YouTube canonicalisée, la langue demandée, la
méthode, la configuration effective et le contenu du binaire CLI et des
outils/modèle applicables. Les fichiers sont relus avant publication pour
éviter de stocker un résultat sous une identité changée. Les dépendances
dynamiques et l'environnement interne de wrappers ne sont pas fingerprintés.
Le cache réutilise un instantané antérieur : aucun contrôle réseau de
fraîcheur des vidéos/sous-titres. Cocher « Retranscrire » pour l'actualiser.
Les résultats historiques sans provenance ne sont pas importés.

HIT : aucun lancement CLI/yt-dlp/Whisper, durée originale et date affichées.
MISS, entrée invalide, bypass et indisponibilité sont visibles. En cas
d'erreur de cache, le traitement reste utilisable ; seuls les résultats
réussis non annulés sont publiés. Le cache ne contient pas les diagnostics
bruts. Le modèle peut prendre quelques secondes à fingerprint-er ; ce temps
fait partie du temps total Web, pas du calcul original mémorisé.

## Qualification

Exécuter les validations habituelles avec le lockfile actualisé et :

```sh
cargo build --locked --release --bins
python3 scripts/qa_web.py --binary target/release/gotoo-vid2txt-web
```

Le smoke test utilise une CLI factice. Il vérifie démarrage, assets, contrat
HTTP, restrictions d'origine, entrées invalides, concurrence, résultat,
échec/reprise, progression native simulée, filtrage des diagnostics, rejet
d'un identifiant d'annulation périmé, annulation et redémarrage.
Le QA CLI Linux existant vérifie aussi l'émission des marqueurs du pipeline
réel avec outils injectés. Le test réel WSL avec navigateur Windows et
Whisper CUDA reste une validation séparée. Ne pas déclarer la phase terminée
avant ces validations.
