# Roadmap et critères de décision

## Vision STRATUM

*From signal to knowledge.*

Vision adoptée le 9 décembre 2026. STRATUM est le nom de travail envisagé pour l'évolution de gotoo_vid2txt ; aucun renommage du dépôt, des binaires ou des API n'est acté par ce document.

### Finalité

Construire un atelier local de transformation de contenus bruts en connaissances intelligibles, interrogeables, exploitables et traçables. Partir de l'audio et de la vidéo ; élargir éventuellement aux documents et aux contenus visuels lorsque les usages et les preuves expérimentales le justifient.

STRATUM ne vise pas une plateforme monolithique ni un agent généraliste omniprésent. Il privilégie des traitements indépendants, des modèles spécialisés et une progression par incréments utilisables.

### Principes fondateurs

1. **Local-first.** Traitements d'analyse et données sous contrôle de l'utilisateur ; accès réseau limité à l'acquisition explicitement demandée. Pas de service d'inférence distant requis.
2. **Enrichissement non destructif.** Préserver les sources, les artefacts intermédiaires et les informations utiles ; une couche enrichit la précédente sans réécrire silencieusement les observations.
3. **Traçabilité.** Relier chaque résultat dérivé à ses sources et, lorsque disponibles, aux passages, timestamps et locuteurs. Conserver la provenance des traitements.
4. **Intelligence spécialisée.** Choisir et qualifier le modèle ou l'algorithme adapté à la tâche. Préférer un traitement déterministe lorsqu'il suffit ; pas de fallback implicite.
5. **Qualification expérimentale.** Comparer qualité, vitesse, RAM, VRAM, énergie et coût lorsque mesurables. Décider sur les compromis de Pareto, non sur un score global arbitraire.
6. **Incertitude explicite.** Distinguer observation, transcription, attribution, affirmation rapportée, interprétation et vérification. Une affirmation extraite n'est pas un fait vérifié.

### Couches conceptuelles

Ces couches décrivent une vision fonctionnelle, pas des modules Rust obligatoires, un schéma de données figé ou une architecture déjà implémentée.

| Couche | Rôle | État au 9 décembre 2026 |
|---|---|---|
| 00 - Source | Acquisition de médias et provenance | Implémentée pour fichiers et URL prises en charge ; documents futurs |
| 01 - Signal | Extraction et normalisation audio | Implémentée |
| 02 - Speech | Transcription et alignement temporel | Transcription implémentée ; segments temporels selon le chemin d'exécution |
| 03 - Dialogue | Attribution des locuteurs, interventions et incertitude | Portage Rust de la fusion simple validé localement, PR #9 ouverte ; intégration automatique à venir |
| 04 - Semantic | Chapitres, thèmes, concepts | À développer |
| 05 - Knowledge | Affirmations, arguments, hypothèses, synthèses sourcées | Expérimentations locales de synthèse ; produit à développer |
| 06 - Memory | Corpus, index, recherche et liens entre sources | Expérimentations locales de recherche lexicale/sémantique ; produit à développer |

Les expériences locales de synthèse et de recherche ne sont pas présentées comme des fonctionnalités intégrées au dépôt.

### Modes d'utilisation cibles

- **Process** : acquérir, transcrire et enrichir un contenu.
- **Explore** : naviguer, rechercher, comparer et interroger le corpus avec retour aux sources.
- **Lab** : qualifier des modèles spécialisés et comparer des stratégies sur des corpus reproductibles.

Les interfaces existantes CLI, Web locale et MCP sont conservées. Les modes sont des catégories d'usage, pas une décision de découpage en exécutables.

## Roadmap fonctionnelle STRATUM

### Priorité immédiate : terminer la diarisation

| Incrément | Objectif | Critère de sortie |
|---|---|---|
| DIAR-P0.5.1 | Moteur Rust et commande autonome `diarize`, SRT/RTTM, backend Nemotron externe | Parité Python/Rust sur français et AMI, smoke test réel CUDA, CI complète avant merge |
| DIAR-P0.5.2 | Fusion fine adaptative | Comparaison simple/globale/ciblée sur corpus figés ; mesurer accords, désaccords, abstentions et conservation intégrale du texte ; ne pas assimiler projection temporelle et vérité terrain mot à mot |
| DIAR-P0.5.3 | Diarisation optionnelle dans `transcribe` | Un seul traitement de transcription, gestion explicite des timestamps et des cas incompatibles, aucune régression sans option |
| DIAR-P0.5.4 | Exposition Web et cache | Contrats de cache tenant compte du backend, du modèle et des paramètres ; isolation des résultats ; tests E2E et préservation des usages existants |

Évidence disponible pour P0.5.1 : [PR #9](https://github.com/gotoo77/gotoo_vid2txt/pull/9), build et contrôles locaux réussis, deux dialogues identiques octet par octet aux résultats Python (podcast français et réunion AMI), exécution intégrée Nemotron CUDA en 23,08 s sur AMI. Au moment de rédaction, la PR n'est pas mergée. Le DER de laboratoire et la parité algorithmique ne garantissent pas la justesse de chaque attribution.

### Enrichissement sémantique et exploitation

Ordre proposé, révisable après chaque qualification. Les noms ci-dessous désignent des capacités de produit et non des sous-projets ou abstractions à créer d'avance.

| Priorité | Capacité | Premier incrément et critère de décision |
|---|---|---|
| P2 | **Chapters** | Chapitrage automatique d'un document audio/vidéo, titres et bornes temporelles ; évaluer pertinence des transitions et couverture, navigation vers la source |
| P3 | **Evidence** | Extraction d'affirmations, arguments, objections et hypothèses avec passage source et timestamp ; mesurer fidélité et erreurs d'attribution ; ne jamais présenter une affirmation rapportée comme vérifiée |
| P4 | **Recall** | Recherche hybride BM25 et embeddings sur un corpus local figé ; comparer à chaque baseline avec jugements de pertinence indépendants, latence et empreinte mémoire |
| P5 | **Synthèses sourcées** | Générer des synthèses reliées aux passages sources ; contrôler couverture, fidélité, omissions et affirmations non étayées |
| P6 | **Vision** | Extraction de textes, diapositives et graphiques à partir de vidéos, alignement avec le discours ; qualifier d'abord un cas d'usage limité |
| P7 | **Nexus** | Relier des passages de documents différents : proximité thématique, contradictions potentielles et références croisées ; vérifier les liens et éviter de transformer une similarité en preuve |
| P8 | **Voice** | Annotation orale, interrogation et restitution vocale locales ; valider une interaction utile avant une interface complète |

Chapters est le premier chantier d'enrichissement sémantique envisagé après la diarisation. Evidence constitue l'axe différenciant : traçabilité et distinction entre propos, interprétation et faits vérifiés.

### Observatory : capacité transverse

Collecter progressivement, pour les traitements réellement implémentés, les informations de provenance et de qualification utiles :

- versions et identifiants des modèles, outils, paramètres et artefacts ;
- durée, débit, mémoire et énergie estimée lorsque mesurables ;
- métriques de qualité, corpus et protocole d'évaluation ;
- limites, incertitudes et décisions expérimentales.

Les mesures doivent préciser leur périmètre et leur méthode. Ne pas confondre énergie GPU et consommation totale, ni benchmark local et score officiel. Éviter une infrastructure générique de benchmarking avant un besoin démontré.

### Gouvernance et limites de scope

- Terminer et figer chaque incrément avant d'introduire une nouvelle couche.
- Réutiliser les contrats et mécanismes de sécurité existants ; aucune refonte imposée par cette vision.
- Pas de nouveau backend, dépendance, modèle de données ou service sans justification et qualification.
- Préserver les comportements existants, la confidentialité des données, les tests et la CI stricte.
- Ne pas versionner les médias, transcriptions privées ou résultats expérimentaux personnels.
- Le renommage STRATUM fera l'objet d'un chantier séparé : disponibilité du nom, compatibilité CLI/MCP, documentation et migration. Aucune disponibilité de marque ou de nom de paquet n'a été vérifiée.

## Roadmap historique et critères de décision

La section suivante conserve les jalons et critères d'origine. Elle documente l'état initial de l'alpha et ne constitue pas un état de validation actualisé au 9 décembre 2026. Les critères de qualité et de sécurité restent applicables.

| Étape | Objectif | Critère de sortie |
|---|---|---|
| M0 - Design | Contrats et boundaries testables | ADR, tests de remplacement de backend, projet modulaire |
| M1 - Core alpha | CLI local/URL, FFmpeg, Whisper, TXT/JSON, sécurité sortie | `fmt`/`clippy`/`test` + fake integration + vrai clip local |
| M2 - Fiabilité | Timeouts, limites de taille/durée, diagnostics, arrêt enfants | régressions adversariales, tests injectés et tests longs |
| M3 - Qualification | OS annoncés, corpus réel, WER/CER, perf baseline, docs auto | CI multi-OS et publication documentée |
| M4 - 2e backend | Adaptateur réellement différent (ex. `transcribe-rs`) | ajouter sans toucher au pipeline, tests comparatifs |
| M5 - MCP | `stdio`, contrats structurés, politique restrictive | test avec au moins un vrai client MCP, audit sécurité agentique |
| M6 - HTTP | Seulement sur besoin démontré | modèle de menace, quotas, auth, tests E2E |

**L'alpha candidate présente actuellement dans l'archive n'est ni M1 validé ni release candidate.**

## GO pour premier push public

Le premier commit peut être étiqueté `experimental`, à condition d'annoncer les limites. Pour une première version recommandée à des utilisateurs, exiger :

- Cargo.lock committé, compilation réelle, `fmt/test/clippy/doc` PASS.
- Zéro défaillance P0 ou P1 non traitée et non explicitement requalifiée.
- Médias réels local et URL testés, sorties protégées.
- Exécution des tests adversariaux sous Linux/WSL ; Windows/macOS soit testés, soit déclarés non supportés.
- README et exemples de la version réellement exécutée.
- Pas de promesse d'API/MCP tant que non implémenté.
