# Architecture de Hérisson

Le [workspace Cargo](Cargo.toml) contient trois crates. Le navigateur exécute du Rust compilé en WebAssembly et du JavaScript. Le serveur de compétition lance aussi du Rust en natif. Pour retrouver une fonctionnalité, partir du parcours utilisateur dans [l’index](docs/README.md), puis suivre le flux correspondant ci-dessous.

## Du relief à l’écran

1. [pyren3d-dem](crates/pyren3d-dem/src/) transforme le modèle numérique de terrain Copernicus en tuiles. Le [MDT05](docs/mdt05.md) affine les niveaux proches. Les tuiles générées résident dans `data/tiles/maladeta`.
2. [Trunk.toml](crates/pyren3d-viewer/Trunk.toml) copie les tuiles présentes dans le site compilé. Pour diagnostiquer un écran sans terrain, vérifier la requête `tiles/index.json` avant d’examiner le rendu.
3. [pyren3d-terrain](crates/pyren3d-terrain/src/) regroupe la projection, le découpage spatial et les niveaux de détail dans `projection.rs`, `quadtree.rs` et `lod.rs`. Pour un tracé qui flotte au-dessus du sol, examiner aussi `redrape.rs`.
4. [pyren3d-viewer](crates/pyren3d-viewer/src/) organise la scène dans `app.rs` et les modules `app_*`. Le rendu passe par `gpu.rs` et les shaders WGSL. WebGL2 est le choix par défaut. Les orthophotos [PNOA](docs/pnoa.md) et [IGN France](docs/ign-france.md) sont chargées à la demande.

## Du profil au bilan

| Pour modifier… | Commencer ici | Vérifier aussi |
| --- | --- | --- |
| Les aptitudes et l’allure | [physio](crates/pyren3d-terrain/src/physio/) avec `calibration.rs`, `downhill.rs` et `estimate.rs` | [Validation](docs/validation-trail.md) et [bancs Python](scripts/validation/) |
| Le déroulement d’une sortie | [sortie](crates/pyren3d-terrain/src/sortie/) et [pilotage dans le navigateur](crates/pyren3d-viewer/src/app_sortie.rs) | [Fantôme](crates/pyren3d-terrain/src/fantome/) et bilan |
| Un incident de course | [race_events](crates/pyren3d-terrain/src/race_events/) | [Règles et déclenchement](docs/evenements-course.md) |
| Les interactions mobiles | [mobile.js](crates/pyren3d-viewer/mobile.js) et [app_mobile.rs](crates/pyren3d-viewer/src/app_mobile.rs) | [Interface de compétition](crates/pyren3d-viewer/race-phone.js) et tests voisins |

Pour expliquer un écart entre prévision et simulation, fixer le parcours, le profil, le sac, la météo et la consigne. Comparer ensuite les temps de passage. En solo, l’accélération de la lecture conserve le pas de simulation décrit dans [Sortie](docs/sortie.md).

## Du navigateur au serveur de compétition

Le client [competition.js](crates/pyren3d-viewer/competition.js) présente les courses. En local, [serve.mjs](server/serve.mjs) sert le site et l’API. Suivre [api.mjs](server/api.mjs) pour les requêtes et [races.mjs](server/races.mjs) pour l’ordre des opérations. Ce dernier maintient une file par course, contrôle les révisions et coordonne les publications. Voir [le traitement d’une commande](docs/competition-aneto.md#traitement-dune-commande) pour suivre une requête jusqu’à la sauvegarde et à la réponse.

Le [sélecteur de simulation](server/simulation.mjs) associe chaque course à un moteur, aux règles et aux données attendues. Pour chaque version, [aneto](crates/pyren3d-terrain/src/bin/aneto.rs), [aneto-171](scripts/build-aneto-171.sh) ou [aneto-140](scripts/build-aneto-140.sh), le serveur réserve [une file au direct et une à la préparation](server/simulation-queue.mjs). Chaque file démarre son [processus Rust](server/aneto-worker.mjs) à la première demande. Après une éviction ou un redémarrage, le direct peut repartir du [dernier point de reprise privé](crates/pyren3d-terrain/src/bin/aneto/checkpoint.rs) validé avec le journal du dossard. Voir [la procédure de reprise et de compilation](docs/competition-aneto.md#version-de-simulation-et-reprise-des-décisions) avant de modifier le moteur.

Le [contrat Node.js](server/worker-contract.mjs) construit les requêtes et contrôle les réponses du [protocole Rust](crates/pyren3d-terrain/src/bin/aneto/protocol.rs). Voir [les règles de compatibilité et le déroulement d’une seconde](docs/competition-aneto.md#échanges-entre-nodejs-et-rust) pour modifier une décision, un champ du direct ou une prévision.

Le [cache des profils](crates/pyren3d-terrain/src/bin/aneto/profiles.rs) évite de transférer le même relief à chaque changement de parcours. Le [journal de course](server/commentary.mjs) reprend le classement au dernier échantillon vérifié. À ×60, les [lectures rapprochées](server/live-reads.mjs) peuvent partager un calcul après vérification des droits et de la révision. Ces optimisations restent locales. Voir [les limites et les mesures](docs/competition-aneto.md#mesurer-les-calculs-répétés).

Les [diagnostics du direct](docs/competition-aneto.md#diagnostiquer-les-performances-du-direct) séparent l’attente par course, la file du moteur, les calculs Rust, le journal et la publication. Ils sont activables par processus avec `ANETO_DIAGNOSTICS=1`.

Le serveur convertit le temps écoulé selon la vitesse commune de la compétition. Si deux appareils divergent, comparer la session, l’identité du coureur et le temps de course avant de modifier le moteur. Voir [le protocole de jeu et la configuration locale](docs/competition-aneto.md).

## Suivi vérifié en Aventure

Le [service Aventure](server/adventure.mjs) relit le journal privé pour chaque lot. Une [file locale](server/adventure-worker.mjs) alimente au plus deux processus [Rust](crates/pyren3d-terrain/src/bin/adventure/main.rs) par instance Node. Chacun charge le relief et les données géographiques une fois. Le personnage, les décisions et le sac sont reconstruits à chaque commande. Un joueur peut donc changer de processus entre deux envois.

Avec `--worker`, le binaire numérote les réponses à partir de 1, refus compris. Le serveur n’envoie qu’une commande à la fois par processus. Il vérifie le numéro puis le [contenu de la réponse](server/adventure-protocol.mjs) avant de libérer le processus. Un refus de jeu laisse le moteur disponible. Une rupture du canal, une réponse inattendue ou un dépassement de délai interrompt le calcul sans renvoyer automatiquement la commande. Le lot suivant peut lancer un nouveau processus. Sans cette option, le binaire conserve son format initial.

La file accepte jusqu’à 16 lots en attente et 32 Mo de commandes sérialisées au total. Les 10 secondes de délai couvrent l’attente et le calcul. Une réponse est limitée à 16 Mo. En cas de saturation, le service répond HTTP 503 sans enregistrer le lot. Un processus est arrêté après 30 secondes d’inactivité. Ces limites s’appliquent séparément à chaque instance. Voir [le banc de mesure](docs/aventure-recette.md#mesurer-la-réutilisation-du-moteur) et [la compatibilité des sauvegardes](docs/aventure-records.md#compatibilité-des-sauvegardes-vérifiées).

## Comptes et données

Le pont [auth.js](crates/pyren3d-viewer/auth.js) relie le navigateur à Supabase. Pour une anomalie de synchronisation, examiner [le compte côté Rust](crates/pyren3d-terrain/src/account.rs), les [fonctions](supabase/functions/) et les [migrations](supabase/migrations/). Distinguer les préférences locales, les données du compte et les autorisations d’import sportif. Les procédures propres à chaque fournisseur figurent dans [l’index](docs/README.md).
