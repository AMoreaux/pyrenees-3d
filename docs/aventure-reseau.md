# Aventure · Dix joueurs sur Supabase local

Cette page décrit le transport historique. Le [relais Cloudflare](aventure-relais.md) possède son propre banc. Le mode journal Cloudflare remplace les appels SQL pendant le jeu.

Le [banc réseau](../scripts/bench-adventure-network.mjs) vérifie que dix joueurs émettent et reçoivent des positions dans le même massif, se regroupent en trois cordées et retrouvent leur place après une coupure. Il complète les [tests déterministes de sauvegarde et de cordée](aventure-recette.md#dix-joueurs-et-trois-cordées). La [recette de lancement](aventure-livraison.md#test-de-charge) prévoit aussi un essai sur téléphones physiques.

Sans relais, le navigateur vérifie la cordée toutes les 240 ms. Si le joueur reste immobile et que les données à envoyer restent identiques, il ne sollicite PostgreSQL que toutes les 1,2 s pour limiter les écritures. Il peut donc voir le départ d’un partenaire avec ce délai. Un mouvement local, une action ou un contrôle technique (assurage, sommet, corde tendue) conserve la cadence habituelle.

## Voir un autre marcheur utiliser son sac

Avec deux personnages visibles en extérieur, placez-vous à quelques mètres l’un de l’autre. Buvez à une flasque sur une bretelle, puis mangez une barre rangée au fond du sac. Le partenaire peut voir la main rejoindre la bouche et, pour la barre, le sac se poser au sol et repartir sur le dos. Mettez la partie en pause pendant la fouille puis reprenez-la. La caméra du partenaire doit rester libre. Sur son appareil, la réduction des animations masque ces gestes.

Le [canal commun](../crates/pyren3d-viewer/adventure-presence.js) envoie les gestes avec les positions de marche pour les deux transports. Lorsqu’un autre marcheur visible se trouve à moins de 30 m, les gestes utilisent le rythme du vol. Le délai visé avant le prochain créneau va de 500 ms à deux joueurs à 2 s à dix joueurs. Il faut y ajouter la vérification périodique du navigateur et le transit réseau. La marche ordinaire conserve le créneau de deux secondes. Quand plusieurs actions brèves s’enchaînent entre deux envois, seule la dernière est retenue. L’entrée dans un refuge, la nage, l’escalade ou le déploiement d’une voile annulent le geste en attente. En cas de perte de liaison, la pose expire au plus tard six secondes après la dernière réception.

Le champ facultatif `handling` décrit [la pose](../crates/pyren3d-viewer/src/outfit/adventure/storage/presence.rs) par des nombres entiers. Ils codent le numéro du geste, son type, la forme de l’objet, la main, le départ, la destination, le compartiment manipulé, le sens du transfert, la durée totale, le temps de manipulation du sac, la progression en millièmes, la pause et la présence d’un second contenant. Un quatorzième entier facultatif indique comment le sac commence et termine le geste en cours. Chaque extrémité prend la valeur 0 pour le sac sur le dos, 1 pour le sac posé fermé, 2 pour le sac posé ouvert. Le code vaut `début + 3 × fin`. Il est omis pour un accès isolé. Les identifiants des objets rangés, les quantités, la déformation du sac et des flasques, les jauges de fatigue et les commandes à venir restent sur l’appareil. Les anciens clients ignorent ce champ. **Rester invisible** coupe le partage. **Masquer** écarte le joueur de la scène. Les fantômes et les silhouettes lointaines gardent leur animation habituelle.

## Voler ensemble

Avec deux comptes distincts, entrez dans la même version du massif et vérifiez dans **Rencontres** que vous êtes visibles. Rejoignez-vous à pied sur la pente. Chacun prépare sa voile puis décolle à son rythme. Quittez tout groupe avant de décoller, même en attente d’un partenaire. Le vol est possible hors traversée et suivi vérifié.

Le compteur de vol indique les autres pilotes visibles dans un rayon de 1 km, dénivelé compris. Il inclut les voiles en préparation. Les marcheurs voient aussi les voiles. Le nom et l’altitude du pilote apparaissent dans la scène et sur la carte. Le suivi à pied et le trajet de rendez-vous s’arrêtent quand la cible déplie sa voile. Ils redeviennent disponibles à l’atterrissage. Un survol ne valide aucune rencontre et ne permet ni invitation ni échange. Les joueurs pilotent indépendamment, sans collision entre eux.

Le [canal commun](../crates/pyren3d-viewer/adventure-presence.js) transmet la position du pilote, son cap, son apparence publique et la posture visible de la voile, y compris le secours. Le carnet de vol, la trajectoire complète, les mesures météo et le contenu du sac restent hors de ces messages. Le partage du profil reste facultatif. **Rester invisible** coupe la diffusion. **Masquer** retire un joueur de son propre affichage. Les mêmes règles valent avec le relais Cloudflare et le transport historique. Les anciens clients ignorent les données de vol et peuvent encore montrer un marcheur sous la voile.

La cadence visée est de 500 ms à deux pilotes et de 2 s lorsque les dix places sont occupées. Les [positions intermédiaires](../crates/pyren3d-viewer/src/adventure_motion.rs) sont interpolées, sans prédire les virages. Une voile en pause confirme sa présence environ toutes les quatre secondes. Après douze secondes sans mise à jour, la voile disparaît. Les deux modèles détaillés les plus proches partagent le budget de rendu avec les marcheurs. Les voiles supplémentaires ou lointaines utilisent une silhouette simplifiée. La visibilité des pilotes dépend donc de la distance, du relief et de la liaison réseau.

Pour contrôler les échanges sans compte, lancer ces tests depuis la racine. Le scénario simule deux pilotes et un marcheur. Les mesures de marche du banc ci-dessous ne mesurent pas la latence en vol.

```sh
node --test crates/pyren3d-viewer/adventure-presence.test.mjs crates/pyren3d-viewer/adventure-party.test.mjs crates/pyren3d-viewer/adventure-map-controls.test.mjs
cargo test -p pyren3d-viewer adventure_motion
```

## Reproduire la session

Utiliser Node 24, npm, Python 3 et Docker local depuis la racine du dépôt. Le [lanceur](../scripts/bench-adventure-stack.mjs) utilise le socket Unix local, un réseau dédié et des ports aléatoires sur `127.0.0.1`. PostgreSQL reste interne au réseau Docker. Chaque exécution crée ses clés, ses comptes synthétiques et sa base temporaire en mémoire. Les conteneurs et le réseau sont supprimés à la fin, y compris sur interruption normale avec Ctrl+C. Aucun fichier de configuration Supabase ni compte personnel n’est nécessaire.

Préparer les dépendances publiques une fois. Le SDK reste dans un dossier temporaire à l’écart des dépendances du jeu.

```sh
essai=$(mktemp -d)
npm install --prefix "$essai" --ignore-scripts --no-audit --no-fund --save-exact @supabase/supabase-js@2.120.0 ws@8.18.3
docker pull postgres:18.4-bookworm
docker pull supabase/gotrue:v2.189.0
docker pull supabase/realtime:v2.68.0
docker pull postgrest/postgrest:v13.0.7
```

Le dernier argument facultatif remplace uniquement la cadence des positions privées pour les comparaisons. La durée va de 60 à 1 800 secondes réelles, divisées en trois phases égales. Les services démarrent et les groupes se forment avant le début du chronomètre.

```sh
node scripts/bench-adventure-network.mjs "$essai" 60 400
node scripts/bench-adventure-network.mjs "$essai" 60
node scripts/bench-adventure-network.mjs "$essai" 1800
```

## Ce que vérifie le banc

1. GoTrue crée onze comptes de test. Le service local confirme les adresses e-mail à la création. Le banc retire cette confirmation aux comptes synthétiques, vérifie le refus de synchronisation pour chacun, puis les confirme avant la connexion par mot de passe. Le fournisseur sportif externe n’est jamais sollicité.
2. Chaque compte crée sa sauvegarde par PostgREST. Les huit premiers obtiennent une place, puis les deux dernières admissions partent ensemble. Le banc vérifie les dix places distinctes, le refus d’un second onglet, le refus du onzième compte et le rejet de son abonnement au canal privé. Une requête de cordée utilisant la session d’un autre propriétaire est refusée.
3. Chaque joueur suit les dix présences sur le canal privé `aventure-maladeta`. Un joueur se rend invisible, libère sa place puis revient. Sept invitations transitent par le canal et sont acceptées via la fonction SQL de cordée. Les dix membres confirment leur équipement dans trois groupes de 4, 4 et 2.
4. Durant les dix premières minutes, les groupes s’éloignent. Pendant les dix suivantes, leurs trajectoires se croisent. Une tenue change et les premiers de cordée saluent leurs partenaires. Durant les dix dernières, les dix joueurs restent dans un rayon de 30 m de La Rencluse. Le banc coupe deux WebSockets et suspend leurs appels de cordée pendant six secondes. Il vérifie la mise en attente des deux groupes concernés, une nouvelle authentification et la récupération des deux places.
5. À chaque phase, chacun des dix joueurs doit avoir envoyé sa position et reçu celles des neuf autres. Le test vérifie l’unicité des sept invitations, le destinataire des gestes privés, la tenue après reconnexion et la confirmation finale des trois groupes. Il échoue en cas de perte du canal commun en régime stable ou de fermeture imprévue. À la cadence du jeu, il exige aussi un 95e percentile de 250 ms maximum pour le transit privé et de 500 ms maximum entre deux positions distinctes.
6. Après les mesures de marche, le banc place une cordée de quatre au deuxième relais de l’Éperon des vents. Le serveur refuse un partenaire éloigné dans la corde. Deux voisins proposent simultanément d’assurer le même grimpeur. Un seul obtient la confirmation. Le banc teste ensuite le changement d’assureur, coupe sa connexion pendant plus de trois secondes et maintient les trois autres joueurs en ligne. Au retour, le groupe récupère sa place, mais une nouvelle demande explicite est nécessaire pour assurer. Les mesures de latence de marche excluent cette phase.

Les quatre bancs locaux utilisent la [liste commune de migrations](../scripts/adventure_migrations.py). Elle suit l’ordre des fichiers `*_adventure_*.sql` et inclut la migration des comptes e-mail. Pour contrôler la liste sans ouvrir de connexion, lancer `python3 -B scripts/adventure_migrations.py`. Ajouter à cette liste toute future dépendance extérieure au préfixe Aventure. Les tests de cordée conservent une sauvegarde créée avant la migration du matériel afin de vérifier sa mise à niveau.

## Retrouver les rencontres après une coupure

Dans **Rencontres**, si le serveur refuse une place, le jeu vérifie avec `adventure_admitted` si le compte en détient déjà une. Dans ce cas, fermer l’autre onglet ou l’autre instance du jeu. Sans renouvellement, la réservation expire 32 secondes après le dernier contact. Si le compte ne détient aucune place, le jeu signale l’indisponibilité sans déduire le nombre de joueurs du refus. En cas d’erreur réseau, il indique un problème de connexion.

Le jeu visible au premier plan réessaie toutes les 5 à 7 secondes après un refus. **Réessayer** permet de devancer cette attente. La fenêtre se met à jour au retour en ligne puis à la réception des premières positions. **Rester invisible** suspend les tentatives. Aucune action ne déconnecte un autre appareil.

## Reprendre une cordée

Lors d’une coupure, la partie conserve sur cet appareil une échéance de 180 secondes réelles, dans une clé propre au compte et au personnage. Elle ne contient aucune position de partenaire. À la réouverture, [le moteur](../crates/pyren3d-viewer/src/app_adventure_presence.rs) bloque la marche et le GPS dès la première image. Le client reprend le temps restant et vérifie la cordée dès que le serveur répond. Une réponse de la connexion précédente ne peut pas autoriser un passage. La confirmation d’une sortie de groupe lève immédiatement le blocage. Passé le délai sans réseau, la reprise reste soumise aux conditions de repli.

Les [tests de reconnexion](../crates/pyren3d-viewer/adventure-party.test.mjs) simulent une ouverture hors ligne à 179 secondes, l’expiration à 180 secondes, un changement de personnage ou de compte, un stockage saturé et une réponse tardive de l’ancienne connexion.

```sh
node --test crates/pyren3d-viewer/adventure-party.test.mjs crates/pyren3d-viewer/adventure-presence.test.mjs crates/pyren3d-viewer/adventure-sync.test.mjs
```

## Comment lire les mesures

Les dix clients du SDK s’exécutent dans un processus Node et partagent une horloge monotone. Les WebSockets Realtime, les requêtes HTTP, les jetons GoTrue, les fonctions SQL et les contrôles d’accès sont réels. Les coordonnées, les équipements et les actions sont synthétiques. Le banc utilise la classe [Massif](../crates/pyren3d-viewer/adventure-presence.js) du jeu et reproduit le protocole de [cordée](../crates/pyren3d-viewer/adventure-party.js). Il ne lance pas dix moteurs 3D.

- **Transit commun** mesure le temps entre l’envoi de la position et son traitement par chaque autre client. À dix joueurs, chaque marcheur émet au plus une fois toutes les deux secondes, avec un créneau propre à sa place. Les positions inchangées sont ignorées.
- **Transit privé** mesure le temps écoulé entre l’envoi d’une position par A et sa réception par B dans une réponse de cordée. Les coordonnées reçues sont rapprochées des coordonnées envoyées. La mesure inclut l’attente de la prochaine requête de B. Le simple aller-retour HTTP mesure seulement une partie de ce délai.
- **Intervalle privé** mesure le temps entre deux positions successives distinctes d’un même partenaire. Une réponse qui répète sa dernière position ne compte pas comme un déplacement. Les deux premières secondes et la fenêtre autour de la coupure volontaire sont exclues des mesures en régime stable.
- **Débit par joueur** additionne les données applicatives WebSocket et les corps des requêtes et réponses PostgREST pendant la marche. Les en-têtes HTTP, le chiffrement, les échanges d’authentification, les fichiers de terrain, la météo et le rendu sont hors mesure. Les pointes correspondent à des tranches d’une seconde.

## Résultats sur boucle locale

Mesures du 19 décembre 2026 sur un Mac16,6 à puce Apple M4 Max sous macOS 26.6.2, Node 24.22.1 et Docker 29.9.3. Les conteneurs utilisent la même machine que les clients. La boucle du banc vérifie les échéances toutes les 30 ms et décale le départ des requêtes des dix clients. Dans le navigateur, la boucle de présence vérifie les créneaux publics toutes les 180 ms.

| Durée et cadence privée | Transit commun p95 | Aller-retour privé p95 | Transit privé p95 | Intervalle privé p95 | Débit par joueur |
| --- | ---: | ---: | ---: | ---: | ---: |
| 60 s à 400 ms | 9,22 ms | 15,92 ms | 344,83 ms | 416,54 ms | 5,89 à 6,79 ko/s |
| 60 s à 240 ms | 3,75 ms | 9,02 ms | 218,29 ms | 253,60 ms | 7,60 à 9,11 ko/s |
| 60 s à 240 ms, six migrations | 6,89 ms | 11,38 ms | 217,19 ms | 255,45 ms | 7,59 à 9,11 ko/s |
| 30 min à 240 ms | 4,42 ms | 9,54 ms | 220,09 ms | 252,12 ms | 7,33 à 8,83 ko/s |

La cadence de 400 ms dépassait l’objectif de transit malgré un aller-retour HTTP inférieur à 16 ms au 95e percentile. Les essais de 60 secondes utilisent la [mise à jour des passages](../supabase/migrations/20261219125500_adventure_passages.sql) et le même scénario de coupure. Le volume applicatif cumulé des dix clients passe de 65,2 à 86,7 ko/s. Ces essais se déroulent sur une machine partagée et les délais peuvent varier avec sa charge.

Sur les **30 minutes réelles**, chacun des dix clients a envoyé des positions et reçu celles des neuf autres pendant chacune des trois phases. Les sept invitations ont abouti une seule fois. Les deux joueurs déconnectés ont récupéré leur place après authentification et les trois cordées ont terminé ensemble. Cette session avait démarré avec les migrations de sauvegarde, de présence et de cordée, avant l’ajout des contrôles glaciaires. Le parcours restait à l’écart des glaciers.

- Les 8 984 positions communes ont donné 80 832 réceptions. L’écart de 24 réceptions par rapport à neuf destinataires permanents correspond à la fenêtre de coupure. Aucune perte en régime stable ni fermeture imprévue. L’intervalle commun au 95e percentile vaut 2 016 ms.
- Les 74 951 appels de cordée ont permis de chronométrer 192 052 positions distinctes de partenaires. Les deux objectifs de délai sont atteints au 95e percentile. Les maxima atteignent respectivement 416 ms de transit et 535 ms entre deux positions.
- Les pointes sur une seconde ont atteint 80 trames WebSocket et 53 requêtes PostgREST. Le dernier essai court avec les six migrations a atteint 150 trames sur une seconde, sans perte en régime stable. Il a transmis 292 positions communes et reçu 2 604 messages de position. La marge au moment des reconnexions reste à mesurer chez le fournisseur.

## Charge et limites

Une interrogation de cordée toutes les 240 ms représente jusqu’à 41,7 appels par seconde pour dix joueurs encordés, soit 150 000 appels par heure de groupe, contre 25 par seconde et 90 000 par heure à 400 ms. S’ajoutent les renouvellements des places, environ 3 000 par heure à dix, les actions et les sauvegardes. Une requête privée en cours bloque la suivante. En solo, le client cesse d’interroger la cordée après confirmation que le groupe est vide.

Le canal commun garde son rythme. Dix joueurs qui marchent en permanence produisent environ cinq positions par seconde et 45 réceptions par seconde, soit 180 000 envois et réceptions cumulés par heure, hors présence et gestes. Ce volume applicatif et le nombre de trames WebSocket observées sont des repères locaux. Pour estimer le coût par heure, relever les messages réellement facturés, les sorties réseau et la charge de base sur une instance de test autorisée.

Ce banc ne mesure ni le délai d’affichage ni la fluidité sur téléphone. Il ne valide pas non plus les quotas du fournisseur, le coût d’une ouverture publique ou une capacité de 100 joueurs.
