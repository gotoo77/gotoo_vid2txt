# Vid2txt-MCP v0.1 — conception et plan

Socle inspecté : `32520b1c856dc5079e12ccec8fbf47ff02cbf999`, arbre propre,
branche de travail `feat/vid2txt-mcp-v0.1`. Aucun serveur MCP existant.

## Décisions validées pour réaliser la mission

Conception et poursuite autonome approuvées le 2026-11-28.

Un binaire Rust séparé, stdio, SDK officiel rmcp 3.12.0 (MSRV 1.88).
Deux outils typés : `video_info` et `transcribe`. Aucun stockage ;
`transcript_get` reporté. CLI et contrat TXT existants conservés.

Alternatives examinées : envelopper la CLI conserverait ses processus non
bornés et son Whisper sans timestamps ; réécrire le moteur serait hors scope.
L'adaptateur MCP réutilise les constructeurs de commandes métier et le parseur
de sous-titres, avec une exécution supervisée propre à la frontière MCP.
Whisper JSON est un chemin additionnel, sans modifier le chemin TXT de la CLI.

La v0.1 MCP est limitée à Linux/WSL : les groupes de processus permettent
l'arrêt de la descendance sans inventer une garantie portable Windows.
Le reste du package conserve ses plateformes existantes.

## Contrat

URL HTTPS YouTube uniquement, identifiant vidéo de 11 caractères ;
reconstruction d'une URL canonique. Aucun chemin, cookie, secret ou option de
programme fourni par le client. Langue optionnelle strictement validée.
Modes `auto`, `captions`, `audio`, bornes finies, positives, ordonnées.

`auto` sélectionne une piste manuelle puis automatique dans la langue voulue ;
seule l'absence de piste déclenche Whisper. Erreur fournisseur, JSON invalide,
restrictions d'accès : erreur explicite, aucun contournement.

Les segments restent absolus et entiers, sélectionnés par chevauchement avec
l'intervalle demandé, sans prétendre découper les mots. Téléchargement et
inférence audio complets en v0.1, puis sélection du résultat : la réponse le
dit explicitement. Les bornes du média traité, de la sélection demandée et
des segments retournés sont distinctes. Pas de timestamps fabriqués.
La langue effective provient de la piste ou du résultat Whisper.

Les données des fournisseurs sont non fiables. Réponses structurées bornées,
provenance, avertissements et erreurs à codes stables ; aucun diagnostic brut
ni chemin local retourné.

## Sécurité de l'exécution

Un seul travail actif, délai global et limites fixes de durée média, d'octets
réseau, de fichiers temporaires et de réponse. Un dossier privé par appel.
Annulation MCP et EOF : arrêt des groupes de processus et nettoyage RAII.
Commandes argumentées sans shell, stdin fermé, stdout capturé et borné,
stderr des dépendances capturé de façon bornée pour classifier les erreurs,
jamais réémis brut. Stdout du serveur réservé au protocole.

yt-dlp utilise un relais CONNECT éphémère local, réservé au travail actif.
Seuls HTTPS/443 et les domaines nécessaires YouTube/Googlevideo sont permis.
Chaque connexion, y compris après redirection, résout et vérifie toutes les
adresses puis se connecte à l'adresse vérifiée ; réseau local et adresses
spéciales interdits. Aucune prise en compte de proxy, configuration, plugin,
cookie navigateur ou moteur JavaScript ambiant. Aucun runtime JavaScript
n'est ajouté en v0.1 : les vidéos qui en exigent un retournent une erreur.
Téléchargement natif yt-dlp de formats HTTPS directs exclusivement, sans
FFmpeg réseau. FFmpeg est limité aux fichiers locaux. Les programmes
installés par l'opérateur restent de confiance : ce
prototype ne remplace pas une sandbox système contre un exécutable compromis.

Revue indépendante de conception effectuée : faisable sans restructuration.
Décisions supplémentaires à appliquer : rejet immédiat `busy` sans file
d'attente ; rejet des directs, durées absentes et disponibilités autres que
publiques ; vérification stricte des timestamps avant le parseur partagé ;
préservation du code régional de la langue. Les quotas incluront des plafonds
par fichier, stdout et octets réseau cumulés, et une surveillance du dossier
temporaire avec dépassement possible entre deux mesures, documenté comme tel.
Les limites d'admission couvrent aussi les trames MCP et les tunnels CONNECT.
Un processus leader terminé ne dispense jamais de tuer les descendants et de
fermer leurs pipes. Les unités Linux sont conditionnellement compilées pour
préserver la CI Windows/macOS existante.

## Plan d'exécution et preuves

- [x] Inspection du socle et gates de référence : fmt, check, 35 tests,
  Clippy strict, rustdoc, release et deux QA Linux PASS.
- [x] Écrire et exécuter des tests de contrat/hostilité avant implémentation.
- [x] Ajouter contrats MCP, validation et supervision ; partager les seuls
  constructeurs et parseurs nécessaires avec les adaptateurs existants.
- [x] Tests réels JSON-RPC stdio : initialize, tools/list, tools/call,
  doubles de yt-dlp/FFmpeg/Whisper, fallback, erreurs, quotas et annulation.
- [x] Tester séparément la vidéo ZGwkmFHDMd0, fr, auto, 840–1080 s : BLOCKED HTTP 429.
- [x] Documenter installation, configuration Codex vérifiée par overrides en lecture seule,
  reproduction, limites et résultats effectivement observés.
- [x] Gates du dépôt et du workspace, revue indépendante et rapport final.

Points de revue : redirections/DNS rebinding ; processus descendants à l'EOF ;
absence de timestamps/langue effective ; dépassement de taille avant parsing ;
aucune régression des scripts CLI historiques.

Pas de push, fusion, déploiement, HTTP public, base de données ni intégration GPE.
