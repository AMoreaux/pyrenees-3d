# Aventure · Recette de la branche

Le [parcours de prise en main](aventure-marche.md) décrit les commandes. Le [plan de livraison](https://github.com/AMoreaux/pyrenees-3d/blob/codex/spec-aventure-v1/docs/aventure-livraison.md) fixe les scénarios A à I et distingue les mesures locales des critères d’ouverture. Les essais suivants utilisent uniquement des profils fictifs, des fichiers locaux et des bases jetables.

## Reproduire la première montée

Construire le terrain comme indiqué dans le [README](../README.md#generate-the-maladeta-tiles), puis exécuter ces commandes depuis la racine du dépôt. Les versions des outils et les dépendances figurent dans le [guide du dépôt](../AGENTS.md).

```sh
(cd crates/pyren3d-viewer && trunk build --release)
python3 -m http.server 8080 --bind 127.0.0.1 --directory crates/pyren3d-viewer/dist
```

1. Dans un profil de navigateur neuf, ouvrir [le jeu en visiteur](http://127.0.0.1:8080/?visiteur=aventure#aventure). Pour reproduire le scénario de repli, bloquer les requêtes vers les autres origines. Choisir le départ proche et garder l’intensité à 65 %.
2. Démarrer le chronomètre réel après la création. Ouvrir la suggestion **La Rencluse** et suivre le GPS. En cas d’imprévu, vérifier que les mètres et l’horloge d’effort restent fixes, puis choisir la première réponse. À l’arrivée, le guidage ciblant le refuge se termine.
3. Relever les gouttes, acheter la flasque de 500 ml et arrêter le chronomètre à la confirmation. Vérifier le débit de 50 gouttes, l’unique flasque vide en main, la capacité du sac à 0 et la charge de 33 g. Remplir, puis boire. Le contenu doit passer à 350 ml et la charge à 383 g.
4. Lancer une sieste. Toucher la carte, recharger après quatre secondes et contrôler la reprise du décompte sans guidage au réveil. Comparer le personnage, le solde et l’eau. Refaire le test en fermant l’onglet pendant un imprévu.
5. Pour vérifier le repli hors ligne, laisser le jeu enregistrer son cache, puis couper le réseau. Depuis le catalogue local, choisir **Reprendre Aventure sur le terrain de base**. Faire un achat au refuge, fermer et reprendre. Dans un profil de test distinct, retirer une tuile essentielle du cache. La reprise doit disparaître et la partie locale rester intacte.

La référence utilise le moteur de `main` à la révision [c58bd09](https://github.com/AMoreaux/pyrenees-3d/commit/c58bd09e46874feac821250b14454acca0f61f7c), les règles Aventure 1, le catalogue du 17 décembre 2026 et le terrain Maladeta GLO-30 niveau 4 pour les contrôles de visite. L’activation des détails fins dépend du navigateur. Les deux témoins Chromium utilisent un écran de 1 240 × 780 et une émulation tactile de 390 × 844. Les graines d’imprévu sont respectivement `2412183166` et `1608172851`. Les marches utilisent le scénario de repli Beau froid. La date civile du second témoin est fixée au 14 juillet à 9 h UTC. Un contrôle complémentaire avec Safari 17.0 sur iPhone 15 simulé couvre la création de l’avatar, le départ GPS et l’ouverture des records et des voies. Un téléphone physique reste à tester.

| Témoin après mise à jour du modèle thermique | Distance relevée à l’entrée | D+ | Solde avant et après achat | Temps réel jusqu’à l’achat |
| --- | ---: | ---: | --- | ---: |
| Chromium sur ordinateur | 1 549 m | 238 m | 131 puis 81 gouttes | 9 min 20 s |
| Chromium avec écran tactile émulé | 1 550 m | 238 m | 131 puis 81 gouttes | 9 min 20 s |

Ces temps incluent les décisions de froid simulé et la confirmation de la commande. Le test relève la position toutes les six secondes environ. Le GPS s’arrête dans la zone du refuge. Sur les deux formats, le test hors ligne séparé a aussi retrouvé la flasque avec 350 ml après réouverture. Si le catalogue s’ouvre pendant l’écriture du cache, il vérifie à nouveau la disponibilité une fois l’écriture terminée. Une ressource manquante empêche la reprise sans toucher à la sauvegarde.

Un autre essai avec l’écran tactile émulé et le suivi des commandes a pris 9 min 39 s jusqu’à l’achat. Le personnage a atteint le refuge après 1 550 m et 238 m de montée. Le solde personnel est passé de 131 à 81. Le moteur de vérification a pu rejouer les commandes enregistrées, valider le même refuge et débiter la flasque une fois. Sa trajectoire et ses conditions propres donnent 1 454 m à la validation, puis un solde de 118 après l’achat. Le classement retient les valeurs du moteur de vérification. Cette mesure distingue le rejeu hors réseau du test HTTP avec compte.

Le [rejeu à conditions fixes](aventure-records.md) mesure séparément le temps de marche du personnage neuf avec le scénario Chaud. Depuis le parking, le trajet simulé prend 11 min 30 s à 65 %, contre 8 min 05 s depuis le sentier. Les deux départs restent distincts dans les records. L’avance au départ ne vaut ni entraînement, ni tampon, ni gain de monnaie.

## Contrôler l’accès et la reprise

- Depuis l’accueil, ouvrir **Aventure** puis utiliser le bouton Retour du navigateur pendant la création du personnage. Les boutons de l’accueil doivent fonctionner immédiatement. Rouvrir **Aventure**, démarrer puis quitter pour retrouver **Reprendre**.
- Sans copie locale, simuler une indisponibilité de la synchronisation sur un compte de test. Vérifier les choix **Réessayer**, **Jouer en visiteur** et **Retour à l’accueil**. Le visiteur ne doit pas écrire dans la partie du compte.
- Le script de préparation du site vérifie les empreintes des fichiers du cache après l’ajout de l’indicateur de compétition dans la page. Tester la reprise hors ligne depuis ce paquet final.

## Contrôles automatisés

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --target wasm32-unknown-unknown -p pyren3d-viewer -- -D warnings
cargo test --workspace
cargo test -p pyren3d-terrain reference_passport -- --ignored --nocapture
node --test crates/pyren3d-viewer/*.test.mjs
cargo build --release --bin adventure
node --test server/adventure.test.mjs
npm run catalogue:verifier
python3 -B scripts/validation/test_score.py
python3 -B scripts/validation/score.py
```

| Lots | Scénario et constat local |
| --- | --- |
| A, B | À 30, 60 et 120 images/s, quatre minutes réelles actives donnent 780 secondes simulées et 240 secondes de météo. Une reprise conserve la charge thermique, le pas incomplet, la digestion et la trace. Les anciens formats de partie sont couverts. |
| C | Une écriture locale refusée pendant l’achat laisse le solde et l’inventaire intacts. Un refus pendant le changement de GPS garde la cible antérieure. Les tests de synchronisation couvrent la réponse perdue, l’appareil en retard, la séparation des comptes et le remplacement du personnage. |
| D | Les tests de sac contrôlent poids, volume, mains, poches, réserve, changement de couche, autonomie et compatibilité des piles. Le catalogue partagé contient 69 références. |
| E, F | Le [test du terrain](../crates/pyren3d-terrain/src/aventure_atlas/terrain_tests.rs) trouve une approche locale avec entrée distincte pour 428 sommets, 82 cols, 98 lacs, 6 refuges, 9 cabanes et 1 gîte. Il cherche une entrée au pas d’un mètre dans 32 directions. Il ne garantit pas une liaison GPS continue depuis le parking. |
| G, H | Les tests d’admission et de cordée couvrent l’expiration, les dons, la dernière ration, le prêt de corde, les suppressions de compte et les limites à 60 et 180 secondes. Une reconnexion au sommet pendant la même visite ne redonne ni tampon ni prime. |
| I | Les deux départs solo sont rejoués par le serveur local. La [recette des records](aventure-records.md#vérifier-les-résultats-et-les-retraits) contrôle l’admission des preuves dans une base de test, les consentements séparés et le retrait sur un second appareil. |

Pour la non-régression de Course, comparer le rapport de `score.py` à celui de la base avec le même outillage. Les 421 lignes concordent sur cette révision. Les contrôles de compétition reconstruisent les moteurs courants et historiques selon [les consignes du dépôt](../AGENTS.md). Les deux sondes d’orthophotos ignorées par défaut sont indépendantes de la vérification des lieux.

## Dix joueurs et trois cordées

Les scripts PostgreSQL demandent un utilisateur local non privilégié et les exécutables PostgreSQL. Ils utilisent des clusters temporaires sans écoute TCP. Le [banc de présence](../scripts/bench-adventure-presence.mjs) ouvre des connexions TCP sur la boucle locale. Il n’envoie rien au service public.

```sh
bash scripts/test-adventure-sync.sh
bash scripts/test-adventure-party.sh
bash scripts/test-adventure-records.sh
bash scripts/test-adventure-verified.sh
python3 -B scripts/bench-adventure-party.py
node scripts/bench-adventure-presence.mjs 72
```

| Essai | Mesure locale | Portée |
| --- | --- | --- |
| [Présence](supabase-auth.md#9-rencontres-dans-aventure) | 350 positions, 3 141 livraisons publiques, 1 378 livraisons privées et 7 invitations en 72 s. Chaque client retrouve neuf partenaires. | Dix connexions TCP sur une machine. La distribution privée est simulée. Le 95e percentile vaut 416 ms entre positions privées et 0,55 ms pour le transit. |
| [Cordées](aventure-conditions.md#mesurer-dix-sessions-sql) | 1 500 positions en 60 s puis coupure et reprise, soit 1 785 appels. Pendant la minute stable, le 95e percentile vaut 3,11 ms et le maximum 7,93 ms. | Dix sessions PostgreSQL distinctes en groupes de 4, 4 et 2. La onzième place et 70 requêtes hors périmètre sont refusées. La coupure de 6 s conserve la place et la validation collective reprend. |

Le [banc réseau](aventure-reseau.md) complète ces mesures avec les services locaux d’authentification, de base de données et de diffusion. Pour vérifier le chemin complet d’une commande, compiler le moteur avec `cargo build --release --bin adventure` puis lancer `node scripts/test-adventure-online.mjs` avec Docker et Node 24. Le test utilise les sept migrations, vérifie le jeton et le personnage, refuse un client sans autorisation et rejoue une commande en double sans avancer une deuxième fois.

Pour contrôler dix suivis actifs, lancer `node scripts/test-adventure-online.mjs --ten`. Après le démarrage de dix personnages indépendants, le test envoie cinq vagues espacées de 3,5 secondes. Chaque lot contient onze pas simulés. Le test vérifie l’horloge, l’avancée et la révision de chaque personnage. Le délai inclut HTTP, les contrôles d’identité, la simulation native et la sauvegarde. Sur la machine du banc réseau, les 50 envois ont abouti avec 115 ms au 95e percentile et un maximum de 116 ms. La météo distante est coupée. Cet essai ne mesure pas le rendu des dix personnages ni le coût de l’hébergement.

## Mesurer la réutilisation du moteur

Depuis la racine, avec les [tuiles de la Maladeta](../README.md#generate-the-maladeta-tiles) disponibles, lancer `cargo build --locked --release --bin adventure` puis `node scripts/bench-adventure-reuse.mjs`. Le [banc local](../scripts/bench-adventure-reuse.mjs) alterne deux points de départ pour dix personnages et compare cinq vagues de onze pas par personnage. Il intercale des commandes invalides et vérifie que les 50 réponses complètes, sauvegardes comprises, sont identiques avec un processus neuf par lot et deux processus réutilisés.

Les médianes et les 95es percentiles incluent les échanges avec le binaire et le contrôle de ses réponses. Le temps de chargement initial des deux processus est exclu des mesures à chaud. Pour inclure les échanges HTTP et la base locale, relancer `node scripts/test-adventure-online.mjs --ten`. Les temps dépendent de la machine et de la charge. Seules l’égalité des réponses et la réutilisation effective des processus sont exigées par le banc de comparaison.

## Avant ouverture

- Rejouer le [test de charge](https://github.com/AMoreaux/pyrenees-3d/blob/codex/spec-aventure-v1/docs/aventure-livraison.md#test-de-charge) pendant 30 minutes avec dix comptes autorisés sur une instance de test, un réseau réel et des téléphones physiques. Mesurer aussi la fluidité, les reconnexions, la consommation Realtime et le coût. Aucun essai local ne valide la capacité à 100 joueurs.
- Examiner les [262 approches de 101 sommets](aventure-conditions.md), notamment les sept variantes dont la pente demande une vérification manuelle. Pour les 327 autres sommets, le contrôle d’arrivée est local. Il ne garantit pas de liaison depuis le départ. Les contrôles utilisent 19 contours de glaciers archivés et cinq zones finales réservées aux cordées.
- Appliquer les [sept migrations et la configuration du suivi](supabase-auth.md#10-suivi-vérifié-daventure) sur l’instance de test. Vérifier la reprise et le retrait des consentements entre deux appareils. Les essais locaux laissent toutes les instances distantes intactes.
