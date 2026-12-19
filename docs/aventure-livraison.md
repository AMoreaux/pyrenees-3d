# Aventure V1 · Plan de livraison

La [spécification produit](aventure-v1.md) fixe les règles et les [scénarios de recette](aventure-v1.md#découpage-et-recette) décrivent les résultats attendus. Ce plan propose un ordre de réalisation et des critères de décision. Les lots ne sont pas encore implémentés. La revue porte sur la branche de spec et sur [Hérisson à la révision 4c1f9d7](https://github.com/AMoreaux/pyrenees-3d/commit/4c1f9d7033a468fc1c6b3f387fce0b024f8e2232), qui inclut les derniers ajustements de physiologie.

**Recommandation.** Développer A et B pour répondre à une question concrète. Après une première montée, le joueur comprend-il ce qui a limité son allure et comment améliorer sa prochaine tentative ? En parallèle, tester la diffusion à 100 joueurs du lot G et documenter les voies de E. Ces deux travaux peuvent changer le coût et le calendrier de la V1. Aucun choix de prestataire ne bloque la première marche.

## Neuf lots jouables

Chaque lien ouvre les tests du lot. Les prérequis indiquent ce qui doit fonctionner pour une démonstration intégrée. Pour travailler indépendamment, démarrer depuis la situation de test indiquée et remplacer seulement les dépendances absentes par des données fixes. Rejouer les tests concernés après chaque raccordement. Les neuf lots font partie de la V1.

| Lot et tests | Prérequis | Situation jouable | Condition de passage |
| --- | --- | --- | --- |
| [A · Marche](aventure-v1.md#a-marcher-et-reprendre) | Aucun | Depuis le parking, monter à pied, lancer le GPS, reprendre la main, interrompre et reprendre la partie locale. | À commandes équivalentes, mêmes positions, effort et état après reprise. Une pause ne rapporte rien. Course et Contemplatif restent indépendants. |
| [B · Première sortie](aventure-v1.md#b-gagner-sa-première-flasque) | A | Partir sans rien, rejoindre un refuge, acheter, remplir et utiliser une flasque en main, dormir puis repartir. | Achat en 5 à 10 minutes réelles sur le trajet de référence, sur téléphone et ordinateur. Vérifier la nuit et la possibilité de repartir après un secours à zéro goutte. |
| [C · Sauvegarde](aventure-v1.md#c-reprendre-hors-ligne-et-sur-un-autre-appareil) | B | Reprendre une partie visiteur au refuge, acheter hors ligne, fermer, rouvrir, synchroniser puis changer d’appareil. | Aucun achat confirmé perdu ou doublé. Une copie ancienne ne peut ni écraser un conflit ni restaurer un personnage remplacé. |
| [D · Équipement](aventure-v1.md#d-optimiser-son-équipement) | B | Au refuge, comparer deux sacs, ranger une veste, acheter une variante et refaire la même montée. | Le bilan explique les écarts. Poids, volume, emplacements et objets visibles concordent. Chaque référence en vente possède un visuel. |
| [E · Conditions](aventure-v1.md#e-choisir-une-voie-selon-les-conditions) | A, D | Devant une bifurcation, comparer deux voies selon la saison, changer d’équipement et faire demi-tour si nécessaire. | Mêmes exigences annoncées et appliquées en manuel, au GPS et hors sentier. Les passages réservés refusent un joueur seul. Aucun tirage supplémentaire après reprise. |
| [F · Exploration](aventure-v1.md#f-explorer-et-préparer-sa-prochaine-sortie) | B, E | Suivre une suggestion écrite, repérer un lac, le visiter, observer un animal puis relire sa trace. | Le rapport du catalogue couvre les 624 lieux de référence. Aucun repérage ne donne de tampon. Une seule prime par découverte. Les conseils restent disponibles localement. |
| [G · Rencontres](aventure-v1.md#g-croiser-les-autres-joueurs) | A, C | Se croiser à la limite de deux secteurs, se retrouver au refuge et échanger un geste. | Valider le [test de charge](#test-de-charge) et la confidentialité des données. Rejouer avec les tenues de D et les interactions de F. |
| [H · Cordées](aventure-v1.md#h-atteindre-un-sommet-en-cordée) | C, E, F, G | Partir à deux, trois ou quatre, franchir un passage réservé, perdre un équipier puis se regrouper ou se replier. | Plusieurs sommets réellement réservés dans le jeu, aucun contournement solo. Une validation par groupe admissible, aucun objet dupliqué et aucun retour payant imposé par une coupure. |
| [I · Comparaison](aventure-v1.md#i-comparer-des-tentatives-vérifiées) | C, F, H | Rejouer son ascension avec un fantôme, filtrer le classement et retirer un partage. | Tentatives invérifiables cantonnées au carnet. Temps bruts, consentements séparés et retrait effectif sur un autre appareil. |

**Fin de lot.** Conserver la version du moteur, du catalogue, du terrain, les conditions, la graine et les commandes de chaque parcours témoin. Joindre le résultat attendu et observé, les appareils et les mesures. Une démonstration avec des partenaires simulés ne valide ni une transaction à deux comptes ni le test de charge. Avant ouverture, rejouer A à I ensemble, y compris les anciens liens Contemplatif, Course, Rejeu et la compétition.

## Ce qui peut bloquer le développement

| Échéance | Constat dans le projet | Travail nécessaire et preuve attendue |
| --- | --- | --- |
| Avant de valider A | Le [déplacement libre](../crates/pyren3d-viewer/src/app_trail.rs) avance le marcheur. Le [pilotage de sortie](../crates/pyren3d-viewer/src/app_sortie.rs) et [Sortie](../crates/pyren3d-terrain/src/sortie/sim.rs) portent la physiologie. L’horloge de sortie sert aussi aux conditions. | Donner au moteur la direction manuelle ou guidée et une heure civile indépendante. Comparer les pas effectivement parcourus et les six fatigues. Sur 4 minutes réelles, attendre 780 secondes d’effort et 240 secondes de météo. |
| Avant le premier achat | L’[instantané solo](../crates/pyren3d-terrain/src/race_events/solo.rs) ne restitue pas tout l’état de Sortie. Le [stockage](../crates/pyren3d-viewer/src/store.rs) peut se rabattre sur la mémoire. | Construire dès A un format de reprise versionné avec le reste du pas, la digestion, les actions en cours et les tirages. Vérifier une interruption pendant l’achat, le repos et un imprévu. Refuser de confirmer un achat sans écriture durable. |
| Avant de valider C | Le [cache actuel](../crates/pyren3d-viewer/race-worker.js) laisse le moteur et le terrain hors du cache de reprise. Une [mise à jour mobile](../crates/pyren3d-viewer/pwa.js) peut recharger la page. | Tester une coupure en marche, une réouverture hors ligne après chargement et un cache incomplet. Garder la copie intacte dans le dernier cas. Isoler les sauvegardes par compte. |
| Avant d’étendre D | Le [catalogue](../crates/pyren3d-viewer/donnees/catalogue-equipements.v1.json) contient 69 articles, dont les gilets 5 et 12 L. Le [rendu](../crates/pyren3d-viewer/src/outfit.rs) est générique. Le [calcul de remplissage](../crates/pyren3d-terrain/src/physio/materiel/effects.rs) estime le volume à partir du poids. | Tester d’abord une flasque tenue sans sac, un gilet et une veste sur téléphone. Utiliser les mêmes emplacements pour le modèle, l’interface et le bilan. Chiffrer la création des visuels sur cet échantillon avant de généraliser aux références et ajouts. |
| Avant de valider E et H | La [matrice actuelle](../crates/pyren3d-terrain/src/physio/materiel.rs) ne suffit pas à distinguer toutes les voies, surfaces et obligations de cordée. Les 624 identifiants ne prouvent pas l’accessibilité des zones. | Produire la liste des voies jouables et leurs contrôles, avec source, date et version du relief. Tester les variantes de l’Aneto, un accès solo et plusieurs sommets réservés. Bloquer la livraison si une approche contourne un contrôle ou qu’un lieu reste irréalisable. |
| Avant les échanges de H | Le [duo actuel](../crates/pyren3d-viewer/src/app_multiplayer/duo.rs) rapproche les partenaires en déplaçant un joueur. Les copies locales peuvent diverger. | Réutiliser l’invitation, vérifier la proximité sur place et réserver au serveur les opérations communes. Tester un don dont la réponse est perdue et un retour d’ancien appareil pendant un prêt. |
| Avant de publier un résultat dans I | La [compétition Aneto](competition-aneto.md) fournit le principe du journal et du calcul Rust côté serveur. Un personnage qui a progressé hors ligne peut avoir un état de départ invérifiable. | Dès C, distinguer les états attestés. Tester la reconstruction d’une tentative depuis un état vérifiable avec les versions et les commandes du parcours. Si une preuve manque, garder les résultats personnels. |

## Première sortie de référence

Prendre comme hypothèse le [parking de La Besurta](../crates/pyren3d-viewer/assets/discover-places.geojson) `parking:way/1530149422` et le [refuge de La Rencluse](../crates/pyren3d-viewer/assets/refuges.geojson) `refuge:way/220270171`. La cabane voisine du parking, `refuge:way/850069362`, est un lieu distinct. Les [sentiers](../crates/pyren3d-viewer/assets/trails.geojson) relient les nœuds proches sur environ 2,36 km. Le premier nœud est à environ 63 m du parking et le dernier à 18 m du refuge. Cette estimation entre nœuds exclut les raccordements, la pente et les obstacles. La durée reste à vérifier avec le relief et le guidage du jeu.

1. Démarrer avec le profil fictif initial, zéro goutte, sans sac, sans chaussures ni frontale. Utiliser une météo estivale fixe pour la mesure reproductible. Refaire le test de nuit puis en conditions hivernales pour déceler un départ bloqué.
2. Mesurer séparément la prise de contrôle, le lancement du GPS, l’arrivée et l’achat confirmé. À ×3,25, 5 minutes continues représentent 975 secondes simulées et 10 minutes en représentent 1 950. Retrancher le temps sans déplacement pour estimer la durée de marche disponible. Sur 2,36 km, finir la marche en 10 minutes réelles demande déjà environ 4,36 km/h simulés avant le temps de boutique.
3. Vérifier que le premier tampon donne 50 gouttes et couvre à lui seul `salomon-soft-flask-500-42` à 50. Remplir la flasque, boire et vérifier les changements de masse et de bilan hydrique. Rejouer avec une charge différente et demander au joueur d’expliquer l’écart d’allure.
4. Si la marche dépasse le budget de temps, raccourcir l’approche de départ. Si l’arrivée est à temps mais l’achat tardif, examiner la boutique. Conserver les règles de Course et le rythme commun. Calibrer ensuite les prix et les aptitudes sur la version du simulateur utilisée pour la livraison.

## Faisabilité et budget pour 100 joueurs

**Conserver Supabase pour les comptes et les sauvegardes.** Le [canal actuel](../crates/pyren3d-viewer/multiplayer.js) est [réservé aux membres](../supabase/migrations/20261216110000_members_only.sql). Le [régulateur](../crates/pyren3d-terrain/src/multiplayer/regulator.rs) limite le monde à [8 émetteurs et 80 événements par seconde](../crates/pyren3d-terrain/src/multiplayer/spec.rs). À huit, chaque joueur envoie une position par seconde. Lever cette seule limite saturerait le canal.

**Comparer deux transports pour les positions.** La simulation individuelle reste locale. Le serveur confirme les actions partagées et les résultats publics. Ne pas écrire chaque position dans la base. Pour les deux essais, conserver les comptes, les contrôles d’accès, les mêmes trajets et la même qualité attendue.

1. **Supabase Realtime par secteurs.** Réutiliser le client et étendre les autorisations aux canaux de secteur. Compter les destinataires réels, y compris les abonnements voisins. Réduire la fréquence des joueurs éloignés. Au refuge, changer le découpage géographique seul ne réduit plus le nombre de voisins.
2. **Relais WebSocket dédié.** Tester en priorité cette option pour le rassemblement. Le relais regroupe les positions pertinentes par destinataire, privilégie la cordée et transmet les tenues uniquement lorsqu’elles changent. Répartir ultérieurement les secteurs entre plusieurs instances derrière le même protocole. Le service demande une supervision et une procédure de reconnexion. Avec [Vercel Functions](https://vercel.com/docs/functions/websockets), prévoir également le partage d’état entre instances et chiffrer les connexions persistantes.

**Décision à l’issue du test.** À qualité égale, retenir la solution dont le coût total est le plus faible, exploitation comprise. Si un seul transport tient le rassemblement, chiffrer ce transport avant engagement. Aucun changement de base de données ni passage à Convex n’est requis pour mener ces essais.

### Ordres de grandeur mensuels

Prix publics en dollars US consultés le 19 décembre 2026. Aucune hypothèse sur l’abonnement réel du projet. Les [limites de débit](https://supabase.com/docs/guides/realtime/limits) et le [décompte des messages](https://supabase.com/docs/guides/platform/manage-your-usage/realtime-messages) sont distincts. Un envoi Broadcast compte une fois, plus une fois par réception. Pour 100 joueurs en mouvement à 1 envoi par seconde, sans écho à l’émetteur, compter `100 × (1 + destinataires moyens)` messages par seconde.

| Hypothèse de diffusion | Messages/s | Messages par heure pleine | Limite de débit par défaut |
| --- | ---: | ---: | --- |
| Chacun vers les 99 autres | 10 000 | 36 000 000 | Dépasse Free (100/s) et Pro (2 500/s) |
| Chacun vers 8 destinataires en moyenne | 900 | 3 240 000 | Sous le plafond Pro en moyenne. Vérifier les pointes et la qualité de proximité. |

Le [calcul du jeu](../crates/pyren3d-terrain/src/multiplayer/regulator.rs) réserve en plus une place à un observateur invisible. Avec lui, le premier scénario atteindrait 10 100 messages/s. Les huit destinataires du second scénario sont une hypothèse de trafic, sans limite de huit participants au jeu.

| Budget illustratif | Volume mensuel | Coût mensuel indicatif |
| --- | --- | ---: |
| Realtime sectorisé, 1 h à 100 joueurs, 8 destinataires moyens | 3,24 millions de messages | 25 $ pour un premier projet Pro |
| Même diffusion, 30 h à 100 joueurs, soit 3 000 heures-joueurs | 97,2 millions de messages | 25 $ + 93 × 2,50 $ = **257,50 $** |
| Realtime avec 25 cordées de 4 pendant 30 h, 3 envois/s vers les partenaires et 1/s vers les autres voisins | 183,6 millions de messages | 25 $ + 179 × 2,50 $ = **472,50 $** |
| Relais dédié, 100 joueurs pendant 30 h, 1 paquet groupé de 1 024 octets par joueur et par seconde, puis 3/s en cordée | 11,06 Go à 1/s ou 33,18 Go à 3/s en sortie | **12 à 18 $** de machine en plus, soit **37 à 43 $** avec un premier projet Pro |

**Effet des cordées.** La fréquence de 1/s sert de référence pour la marche ordinaire. Elle ne permet pas de tenir l’intervalle cible de 500 ms entre partenaires. Pour l’essai en cordée, inclure les trois partenaires dans les huit voisins initiaux puis adresser deux envois supplémentaires par seconde aux seuls partenaires. Realtime passe à 900 + 100 × 2 × (1 + 3) = 1 700 messages/s, avant les pointes. Pour le relais, tripler la fréquence des paquets groupés multiplie par trois le trafic sortant. Mesurer aussi la charge de traitement avant de retenir la même taille de machine.

Les [tarifs Supabase](https://supabase.com/pricing) incluent 5 millions de messages mensuels en Pro puis 2,50 $ par million entamé. Les calculs supposent que le quota est intégralement disponible et les dépassements autorisés. Le relais prend pour repère les [machines partagées DigitalOcean](https://www.digitalocean.com/pricing/droplets) de 2 Gio avec 1 ou 2 processeurs virtuels. La capacité de ces machines et la taille des paquets restent à mesurer. Le nombre de destinataires et la fréquence utile doivent être relevés dans les deux essais pour comparer le service réellement rendu.

**Autres coûts à mesurer.** Les prix ci-dessus excluent les échanges de présence et d’invitations, les reprises réseau, la validation serveur, la diffusion du relief et des modèles 3D, la météo, les sauvegardes supplémentaires, l’exploitation et les taxes. Les dialogues prédéfinis ne nécessitent aucun appel à un service d’IA. La production des visuels et la validation géographique représentent du travail d’équipe à estimer séparément.

- À 100 joueurs, une sauvegarde locale toutes les 15 secondes donne 24 000 écritures par heure sur les appareils. Un envoi distant par minute de 16 Kio en moyenne donnerait 6 000 requêtes et environ 98 Mo transmis par heure, hors opérations importantes. Mesurer la taille des changements seuls, sans renvoyer l’historique à chaque écriture.
- Pour estimer le stockage des traces, tester un point de 16 octets toutes les 5 secondes simulées. À ×3,25, cela donnerait 2 340 points par heure de marche et environ 112 Mo bruts pour 3 000 heures-joueurs. Ajouter les index, réplications et autres données. Conserver séparément les événements précis de franchissement et de chronométrage.

### Test de charge

Le [banc de compétition](competition-aneto.md) donne un repère de calcul Rust. Il ne valide pas les échanges de 100 joueurs sur appareils réels. Utiliser un environnement de test et inclure le réseau et la base. Les durées et seuils suivants sont des propositions pour comparer les prototypes.

1. Faire évoluer 100 clients authentifiés en mouvement pendant 30 minutes. Consacrer 10 minutes à la dispersion, 10 aux croisements de secteurs et 10 au même refuge. Inclure un téléphone et un ordinateur réels. Rejouer les mêmes mouvements avec chaque transport.
2. Former des groupes de 2 à 4, envoyer des invitations, changer une tenue, couper puis rétablir plusieurs connexions. Refaire le scénario avec les cordées réelles de H. Dépasser ensuite 100 pour identifier le premier facteur limitant.
3. Mesurer par phase les émetteurs reçus, les temps de transit, l’intervalle entre positions, les pertes, les reconnexions, les images par seconde sur chaque appareil, le processeur, la mémoire, les octets et le coût par heure. Distinguer transport, attente entre deux envois et interpolation de l’avatar.
4. **Seuils proposés.** Exiger 100 joueurs capables d’émettre et de recevoir, aucune interaction dupliquée, aucun partenaire perdu à une frontière et aucune exclusion durable après reconnexion. En régime stable, viser pour les partenaires en mouvement un intervalle entre positions reçues inférieur ou égal à 500 ms au 95e percentile et un transit inférieur ou égal à 250 ms au même percentile sur le réseau de test. Viser au moins 30 images/s pendant 95 % du temps sur le téléphone de référence. Archiver les modèles d’appareils et les caractéristiques réseau. Si un seuil échoue, corriger la diffusion ou le rendu puis recommencer avant de choisir le transport.

## Couverture des 29 décisions

Les références renvoient aux [scénarios de recette](aventure-v1.md#découpage-et-recette). La dernière colonne distingue les points à mesurer ou à préciser pendant le développement. Les seuils de test proposés ne constituent pas de nouvelles décisions produit.

| N° | Choix retenu | Tests | Vérification prioritaire |
| ---: | --- | --- | --- |
| 1 | Rythme commun à ×3,25 et services essentiels permanents | A3, B1 | Garder les repas et la présence du gardien liés au calendrier local. |
| 2 | Déplacement manuel et GPS de Découverte | A2, A4 | Une seule avancée physique par pas. |
| 3 | Premier achat en 5 à 10 minutes | B1, B2, B5 | Vérifier les gains et chronométrer le trajet et la boutique, y compris au toucher. |
| 4 | Représentation 3D par référence | D6, G4 | Vérifier les variantes visibles et les performances mobiles. |
| 5 | Sauvegarde locale et synchronisation Supabase | C1, C3, C4 | Distinguer coupure, réouverture et conflit. |
| 6 | Arrêt, sieste et sommeil gratuits | B3 | Vérifier 30 et 120 secondes réelles actives. |
| 7 | Secours à 20 % des gains de sortie | B4, B5, H2 | Arrondir, plafonner au solde et préserver le repli gratuit prévu. |
| 8 | Soleil et météo communs en temps réel | A3, G1 | Reprise au même instant du massif sans effort rétroactif. |
| 9 | Passeport complet et cinq raretés | F1, F5 | Vérifier 428 sommets, 82 cols, 98 lacs et 16 hébergements. |
| 10 | 100 joueurs actifs simultanément | G2, G4 | Tester les croisements et le rassemblement au refuge. |
| 11 | Cordées de 2 à 4 et sommets réservés | H1, H3 | Valider chaque partenaire et chaque passage. |
| 12 | Attente de 180 secondes puis repli possible | H2, H3 | Reconnexion juste avant et à l’échéance. |
| 13 | Voies réelles, saison et emprise des glaciers | E3, E4, H1 | Distinguer les exigences de matériel et de cordée. |
| 14 | Contemplatif indépendant d’Aventure | A1 | Préserver les liens et empêcher tout gain croisé. |
| 15 | Imprévus dépendant de l’effort et des conditions | E2, A4 | Vérifier le tirage unique et les anciennes courses. |
| 16 | Capacité, poids et emplacements du sac | D1, D4 | Vérifier les mains, le seuil de ballottement et le rangement. |
| 17 | Achats définitifs et propriété du matériel | D3, H4 | Distinguer un don de nourriture du portage d’une corde. |
| 18 | Essentiels communs et spécialités locales | D2 | Vérifier les six boutiques et le dévoilement à la visite. |
| 19 | Nuit et frontales | E1, G4 | Première nuit sans lampe, autonomie et faisceau distant. |
| 20 | Gardiens conseillers et expéditions facultatives | F4, B6 | Ne verser qu’une prime pour le même objectif de découverte. |
| 21 | Dialogues prédéfinis sans IA | F4 | Tester les réponses locales avec données manquantes. |
| 22 | Gestes et messages prédéfinis | G3 | Vérifier les destinataires et l’absence d’action implicite. |
| 23 | Personnalisation sans avantage physique | D5, G4 | Comparer les résultats à profil identique. |
| 24 | Un aventurier par compte | C2, C3, H4 | Tester le remplacement et le retour d’une ancienne copie. |
| 25 | Classements facultatifs sur résultats vérifiés | I1, I4 | Vérifier le départ, les passages et le consentement collectif. |
| 26 | Chronos bruts et filtres | I2 | Filtrer les tentatives avant de retenir les meilleurs temps. |
| 27 | Fantômes personnels et partage distinct du chrono | I3, I4 | Retirer la trace indépendamment du résultat. |
| 28 | Carte progressive et historique des expéditions | F2 | Distinguer fréquentation, surface et passeport. |
| 29 | Identification par proximité, jumelles, gardien ou joueur | F3, G4 | Révéler un repère sans créditer une visite. |
