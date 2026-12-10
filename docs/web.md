# WEB-P0.2 + WEB-CACHE-P0.1 + MULTI-P0.2-WEB - interface locale (candidat)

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
sont Whisper (défaut Web), Auto et sous-titres YouTube seuls ; l'export est TXT.
Sur Facebook et Instagram Reels, Whisper et Auto utilisent le pipeline audio existant,
sans recherche de sous-titres YouTube. L'IHM masque et désactive « Sous-titres YouTube
uniquement » pour un Reel valide et revient à Whisper si cette source était
sélectionnée. Le serveur refuse cette combinaison avant création du job,
lecture du cache ou lancement de la CLI, même en retranscription forcée.
Les trois modes YouTube restent disponibles.

## Diarisation Web (DIAR-P0.5.4-A, candidat)

Activer explicitement la fonctionnalité au démarrage du serveur, en ajoutant
`--diarization-device cuda:0` et, si nécessaire, `--nemo-bin /chemin/nemo-speech`.
Utiliser un modèle Whisper small multilingue pour la fusion adaptative.
Le modèle Nemotron 3 Diarization doit être disponible localement selon le
contrat de NeMo Speech. Les chemins et le périphérique restent des paramètres
opérateur ; ils ne sont pas acceptés dans les requêtes HTTP.

Le champ JSON optionnel `diarization` accepte `none` (défaut), `simple` et
`adaptive`. Les sous-titres seuls sont incompatibles avec la diarisation ;
Auto devient Whisper dans ce cas. L'interface verrouille la source et affiche
le résultat en texte brut, exportable en Markdown (`dialogue.md`). Aucun rendu
HTML du contenu produit. Les locuteurs restent des identifiants anonymes.

Le suivi accepte le marqueur réel `diarization` (diarisation et fusion).
La transcription temporisée ne transmet actuellement pas les diagnostics
Whisper ; la progression et le backend CUDA restent non confirmés en l'absence
de signal fiable. Les étapes sont observées, pas simulées.

**Cache :** les dialogues ne consultent ni n'alimentent le cache TXT v1,
même lorsque `refresh` est false. Aucune modification de la formule v1,
aucune purge. La provenance du modèle Nemotron et la persistance des artefacts
intermédiaires sont des incréments ultérieurs. Les dialogues sont conservés
en mémoire pour le résultat courant, exportables explicitement ; le serveur
nettoie les artefacts temporaires selon son contrat existant.

Les tests HTTP injectés vérifient admission, argv, isolement du cache,
progression, échec et annulation pendant la diarisation. Le test DOM vérifie
l'état du formulaire, les étapes et le format du résultat. Qualification
réelle navigateur/WSL/CUDA à effectuer séparément avant clôture.

## Contrat et limites

- URL HTTPS YouTube watch, shorts et youtu.be ; canonicalisation en watch
  avec un identifiant vidéo de onze caractères, règles existantes inchangées.
- Facebook : uniquement `https://www.facebook.com/reel/<id>`, avec 1 à 32
  chiffres ASCII. Cette URL exacte est aussi son identité canonique ; les
  éventuels zéros initiaux sont conservés. Rejet du slash final, de toute
  query/fragment (même vides), des ports explicites (même 443), de userinfo,
  des séparateurs/identifiants encodés, segments supplémentaires ou normalisés
  (`..`), antislashs, espaces/contrôles et autres variantes orthographiques.
  Le parseur URL existant est utilisé ; le texte brut doit aussi correspondre
  exactement à la forme autorisée. `/watch`, `fb.watch`, hôtes mobiles,
  et autres variantes Facebook ne sont pas pris en charge.
- Instagram : uniquement `https://www.instagram.com/reels/<id>/`,
  avec exactement 11 caracteres ASCII alphanumeriques, tirets ou underscores.
  Le slash final est obligatoire. Le texte brut doit correspondre exactement
  a cette forme canonique. Les variantes `/reel/`, `/p/`, les parametres,
  fragments, ports explicites et autres hotes sont exclus.
- Les autres plateformes ne sont pas prises en charge par le Web.
- Pas de fichiers locaux ni d'URL arbitraires. Pas d'options CLI contrôlées
  par l'utilisateur Web. Le contrat CLI, plus général, reste distinct et
  inchangé ; un succès CLI n'est pas une qualification du Web.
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
  L'allowlist d'entrée n'est pas un sandbox réseau de yt-dlp et ne garantit
  pas une protection SSRF exhaustive. Aucun cookie, authentification ou
  contournement des restrictions des plateformes n'est ajouté.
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

La clé SHA-256 couvre l'URL complète canonicalisée YouTube, Facebook ou Instagram, la langue demandée, la
méthode, la configuration effective et le contenu du binaire CLI et des
outils/modèle applicables. Les fichiers sont relus avant publication pour
éviter de stocker un résultat sous une identité changée. Les dépendances
dynamiques et l'environnement interne de wrappers ne sont pas fingerprintés.
Le cache réutilise un instantané antérieur : aucun contrôle réseau de
fraîcheur des vidéos/sous-titres. Cocher « Retranscrire » pour l'actualiser.
Les résultats historiques sans provenance ne sont pas importés.
La formule et la version 1 des clés restent inchangées : les hôtes et chemins
complets séparent déjà les plateformes. Aucune migration, invalidation globale
ni purge ; les entrées YouTube compatibles restent réutilisables. Un binaire
CLI recompilé dont les octets changent invalide normalement son ancienne
empreinte, selon le contrat existant. Une fixture fige explicitement une clé
YouTube de référence calculée avant cette extension.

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
node scripts/qa_web_ui.js
```

Le smoke test utilise une CLI factice. Il vérifie démarrage, assets, contrat
HTTP, restrictions d'origine, entrées invalides, concurrence, résultat,
échec/reprise, progression native simulée, filtrage des diagnostics, rejet
d'un identifiant d'annulation périmé, annulation et redémarrage. Facebook et Instagram :
argv observé pour Whisper/Auto, refus des sous-titres seuls malgré une entrée
cache candidate valide, MISS/HIT sans nouvelle CLI, bypass, HIT après
redémarrage, échec/annulation sans publication. La formule v1 est également
vérifiée par un oracle indépendant dans le QA HTTP. Le test JS utilise les
assets réels avec un DOM minimal : disponibilité des sources, retour vers
YouTube, réactivation du formulaire, étapes prévues sans sous-titres Facebook ou Instagram.
Il ne remplace pas un navigateur réel.
Le QA HTTP vérifie que le port est libre puis attend le signal de démarrage
de son propre processus avant toute requête. Si un serveur est déjà présent,
il échoue sans le contacter ni lancer un second serveur. Pour tester dans ce
cas sans arrêter le service existant, utiliser la commande en espace réseau
isolé du relevé de validation.
Le QA CLI Linux existant vérifie aussi l'émission des marqueurs du pipeline
réel avec outils injectés, ainsi que Facebook et Instagram Auto/Whisper sans appel aux
options de sous-titres/metadata YouTube. Le test réel WSL avec navigateur Windows et
Whisper CUDA reste une validation séparée. Ne pas déclarer la phase terminée
avant ces validations.

## Qualification MULTI-P0.1

Base vérifiée : branche cache `feat/vid2txt-web-cache-p01`, commit
`ca183e705cf334b72c5ecf4fd29e451d364558bf`, non intégrée à `main` au préflight
du 2026-12-06. Travail : `feat/vid2txt-web-facebook-p01`. Les résultats
automatisés et limites sont consignés dans [le relevé de validation](validation/web-facebook-p01.md).

**CLI réelle : PASS rapporté par l'opérateur**, avant cette mission (date du
run non fournie), sur `https://www.facebook.com/reel/2293031198220525`, mode
Auto, yt-dlp, FFmpeg et Whisper.cpp CUDA avec `ggml-small.bin`. Paramètres
opérateur : yt-dlp `~/.local/bin/yt-dlp-vid2txt`, Whisper
`~/dev/whisper.cpp/build-cuda/bin/whisper-cli`, modèle
`~/dev/whisper.cpp/models/ggml-small.bin`. Aucun changement moteur nécessaire.
Audio 703,8 s ; acquisition 3,708 s ; audio 2,833 s ; inférence 74,691 s ;
export 0,087 s ; total 81,321 s ; TXT 2 044 mots / 12 008 octets ; français
détecté, score 0,9892 ; backend CUDA0 confirmé. Observations d'un seul run,
sans garantie générale de qualité, compatibilité ni performance ; aucun
contenu de la transcription n'est conservé dans le dépôt.

**Web réel WSL/navigateur/CUDA : PASS opérateur.** Voir le relevé de validation. Intégré à main par la PR #7 (`adc0c64`).
Aucun téléchargement réel n'est lancé par les tests automatisés.

Depuis un terminal opérateur, après compilation, lancer la commande suivante.
Le contrôle de port échoue si un service occupe déjà 8780 : ne pas arrêter ce
service automatiquement. Au préflight, une instance existante occupait ce port ;
les QA HTTP ont donc utilisé un espace réseau isolé et un cache temporaire.
L'opérateur doit choisir lui-même quand rendre ce port disponible pour le candidat.

```bash
(
  set -eu
  cd "$HOME/dev/gotoo_vid2txt"
  python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 8780)); s.close()'
  web_fb_cache="$(mktemp -d /tmp/vid2txt-facebook-web.XXXXXX)"
  ./target/release/gotoo-vid2txt-web \
    --cli-bin "$PWD/target/release/gotoo-vid2txt" \
    --yt-dlp-bin "$HOME/.local/bin/yt-dlp-vid2txt" \
    --whisper-bin "$HOME/dev/whisper.cpp/build-cuda/bin/whisper-cli" \
    --model "$HOME/dev/whisper.cpp/models/ggml-small.bin" \
    --cache-dir "$web_fb_cache"
)
```

Ouvrir http://127.0.0.1:8780 dans le navigateur Windows. Vérifier :

1. Sélectionner « Sous-titres YouTube uniquement » sur une URL YouTube,
   puis coller le Reel qualifié : retour à Whisper, option sous-titres
   désactivée et aide Facebook visible. Revenir à YouTube : trois modes
   disponibles. Répéter après fin de traitement.
2. Choisir Auto et la langue voulue, laisser « Retranscrire » décoché : MISS,
   acquisition/audio/Whisper/export, chronomètre, annulation disponible,
   résultat copiable et téléchargeable. Ne pas inclure la transcription dans
   les preuves Git. « CUDA confirmé » seulement si le diagnostic est observé.
3. Relancer avec les mêmes URL, langue et mode : HIT, résultat identique,
   aucune nouvelle inférence annoncée. La preuve d'absence de lancement CLI
   provient du compteur automatisé ; la seule rapidité ne prouve rien.
4. Cocher « Retranscrire » : bypass et nouveau calcul. Pour vérifier le HIT
   persistant manuellement après redémarrage, conserver et réutiliser le même
   répertoire temporaire privé avec `--cache-dir` (la commande ci-dessus en
   crée un nouveau à chaque exécution).
5. Consigner séparément PASS/FAIL réel, navigateur/WSL, mode/langue, états
   de cache et CUDA observé ou non ; la qualification reste PENDING jusque-là.


## Qualification MULTI-P0.2-WEB - Instagram

Date : 2026-12-06.
Baseline : `adc0c64`.
Branche : `feat/vid2txt-web-instagram-p01`.

### Qualification CLI réelle

Environnement WSL, RTX 5060, Whisper.cpp CUDA, ggml-small.bin.

| Média | Durée audio | Durée totale | Résultat |
|---|---:|---:|---|
| Reel musical | 64,5 s | 12,79 s | PASS technique |
| Reel avec parole française | 104,4 s | 14,71 s | PASS |

Le second Reel produit 272 mots intelligibles.
Le premier ne qualifie pas la reconnaissance de parole.
Aucune mesure WER ni garantie générale de compatibilité.

### Validation automatisée

- RED puis GREEN sur les nouveaux tests Rust et JavaScript : PASS.
- Rustfmt, cargo check, 65 tests Rust, deux benchmarks : PASS.
- Clippy strict et compilation release : PASS.
- QA CLI Facebook et Instagram Auto/Whisper : PASS.
- QA sous-titres YouTube : PASS.
- QA HTTP, cache et argv sur les trois plateformes : PASS.
- QA JavaScript avec les assets réels : PASS.
- Protection du port occupé : PASS en namespace indépendant.

Le test de protection du port a initialement échoué pendant
la préparation de sa fixture après le QA HTTP. Il passe sans
modification du test dans un nouvel espace réseau.
La cause TCP précise n'a pas été démontrée.

### Qualification Web réelle

PASS opérateur, navigateur Windows et serveur WSL.
Un troisième Reel Instagram a été traité avec succès.

- Libellé Instagram et disponibilité des modes : PASS.
- Sous-titres YouTube masqués : PASS.
- MISS, CUDA confirmé, résultat enregistré : PASS.
- Transcription intelligible : PASS.
- HIT sans nouvelle inférence annoncée : PASS.
- Retranscription forcée, BYPASS et CUDA confirmé : PASS.
- Retour vers YouTube et Facebook : PASS.

La persistance après redémarrage et l'absence de lancement CLI
sur HIT sont couvertes par le QA HTTP injecté.

Aucun contenu de transcription ni média conservé dans Git.

### Décision

Qualification fonctionnelle locale : PASS.
Intégration Git et CI distante : restantes au moment de ce relevé.

Le moteur CLI, MCP, la formule du cache v1 et les dépendances
restent inchangés. Aucun support générique des sous-titres
Instagram ni des autres formes d'URL n'est revendiqué.
