# Crêtes · Aventure V1

**Statut proposé pour discussion.** Cette spécification décrit une évolution du [jeu actuel](../PRODUCT.md) dans la Maladeta. Les seuils, prix et profils proposés servent au premier test jouable. Ce sont des réglages de jeu, sans valeur de conseil sportif ou d’alpinisme.

## Le premier choix du joueur

Depuis La Besurta, le joueur aperçoit l’Aneto. Il part en sous-vêtements, sans équipement et sans argent. Il marche vers un refuge, gagne ses premières gouttes de sueur et découvre ce que lui coûte une montée. Au refuge, il peut acheter une flasque pour aller plus loin ou économiser pour des bâtons. Plus tard, il revient avec des crampons pour franchir un passage qui lui résistait.

**Critère de réussite de la V1** • Sur le même versant, le joueur peut expliquer pourquoi sa deuxième tentative se passe différemment. Le bilan distingue l’effet de son allure, de son sac et de ses aptitudes. Un joueur qui ignore les détails du modèle doit pouvoir atteindre le premier refuge et y acheter un objet utile.

## Entrée et monde ouvert

- Ajouter **Aventure** sur ordinateur et téléphone. Renommer l’activité libre **Découverte** en **Contemplatif** dans les menus, aides et libellés accessibles. Conserver les identifiants internes, liens et préférences. Le [panneau de recherche d’itinéraires](decouverte.md) garde sa fonction. Préserver Course, Rejeu et les compétitions.
- Proposer « Commencer » puis « Reprendre ». Utiliser La Besurta comme départ et tester La Rencluse comme première destination. Choisir un scénario initial estival déterministe où le refuge est ouvert et le chemin praticable sans matériel. Vérifier ce trajet sur les données du jeu avant de le retenir. Si le site est indisponible, sélectionner un autre refuge ouvert accessible à pied et l’indiquer avant le départ.
- Montrer le nom, la direction et la distance du refuge. L’objectif est facultatif. La carte et la caméra restent libres. Seul le personnage au sol progresse. Déplacement manuel à vitesse de simulation normale, avec les commandes d’intensité de Course. Aucun gain par déplacement de caméra, saut de position, pause, rejeu, accélération ou temps hors ligne.
- Le terrain décide du passage. En cas de refus, conserver la dernière position valide, indiquer le matériel requis et permettre de rebrousser chemin. Aucun sommet ne demande un niveau arbitraire.

## Une seule simulation de performance

Chaque pas validé de [Sortie](sortie.md) fournit le déplacement, le temps, l’effort et les changements physiologiques. Aventure consomme ces résultats une fois. Les calculs de prévision, les tentatives bloquées et les rafraîchissements de l’interface ne créent aucun gain.

| Existant à reprendre | Travail propre à Aventure |
| --- | --- |
| [Intensité et allure](intensite-allure.md), [fatigues](../crates/pyren3d-terrain/src/physio/performance.rs) cardio, jambes, bras, mentale, digestive et thermique | Fournir le profil du personnage et expliquer les facteurs limitants au bilan |
| [Sac](sac.md), [hydratation](hydratation.md), [vêtements](vetements.md) | Alimenter le sac depuis les biens acquis et décompter les consommables |
| [Catalogue et effets du terrain](terrain-equipements.md), [franchissement](materiel.md) | Associer prix et disponibilité aux références, vérifier les effets en déplacement libre |
| [Refuges](refuges.md), [observations de faune](../crates/pyren3d-viewer/src/app_fauna.rs) | Ouvrir la boutique et attribuer les premières découvertes |
| [Présence](../crates/pyren3d-terrain/src/multiplayer/mod.rs) et [duo](../crates/pyren3d-terrain/src/multiplayer/duo.rs) | Reconnaître Aventure, valider une rencontre et une ascension commune |

### Un personnage indépendant

Même profil fictif pour tous, VO₂ max initiale de 40 ml/kg/min, autres paramètres issus d’un profil de référence versionné. Fixer notamment la taille, la masse, les paramètres cardiaques et le débit de sueur dans ce profil avant calibration. Ne jamais lire ni réécrire le profil Course, les imports sportifs ou le sac personnel. Un sac vide explicite doit rester vide, même en terrain hivernal. Tester le coût de déplacement sans chaussures, car le moteur utilise une masse de référence implicite.

Les [neuf aptitudes](../crates/pyren3d-terrain/src/physio/aptitudes.rs) utilisent des scores internes de 0 à 100, avec 50 comme référence. Afficher cinq rangs aux scores 0, 25, 50, 75 et 100. Commencer au premier rang. Stocker les compteurs d’expérience à part et respecter la conversion existante lors de la construction du profil. Aucun multiplicateur de vitesse supplémentaire.

| Aptitude | Compteur cumulé en mouvement | Seuils des rangs 2 à 5 |
| --- | --- | --- |
| Montée | D+ validé en mètres | 500 / 2 500 / 10 000 / 40 000 |
| Descente | D- validé en mètres | 500 / 2 500 / 10 000 / 40 000 |
| Technique | Kilomètres avec coefficient de technicité supérieur à 1 | 1 / 5 / 20 / 80 |
| Bâtons | Kilomètres avec bâtons utilisés | 2 / 10 / 40 / 160 |
| Digestion | Grammes de glucides assimilés | 30 / 150 / 600 / 2 400 |
| Chaleur | Minutes en état thermique chaud, hors alerte critique | 10 / 45 / 180 / 720 |
| Altitude | Minutes au-dessus de 2 000 m | 15 / 60 / 240 / 960 |
| Endurance | Minutes actives au-delà des 15 premières de chaque sortie | 15 / 60 / 240 / 960 |
| Récupération | Cycles de souffle de moins de 50 % à plus de 90 % en mouvement | 3 / 15 / 60 / 240 |

Afficher immédiatement le rang acquis et appliquer le nouveau profil au prochain départ après repos. Conserver les compteurs excédentaires. Pour la VO₂ max, tester un gain de 1 après 1, 3, 6, 10 heures actives puis aux seuils triangulaires suivants, plafond de 55. Comparer au profil de référence sur le même trajet avant de figer ces valeurs. Si le cumul des neuf scores faibles rend le départ impraticable, relever le score initial commun.

## Gouttes de sueur

Sur les pas en mouvement, cumuler 10 gouttes par kilomètre, 20 par 100 m de D+ et 10 par 100 ml de sueur simulée. Plafonner la part de sueur à 10 gouttes par minute active, calculée sur chaque pas. Garder les fractions en unités fixes entre sessions et ne rendre dépensables que les gouttes entières. Utiliser les pertes brutes, indépendamment de l’eau bue. La chaleur et les vêtements ne doivent pas faire de la surchauffe la stratégie dominante.

| Première découverte | Gouttes |
| --- | ---: |
| Refuge, lac ou espèce | 50 |
| Sommet sous 3 000 m | 150 |
| Sommet à partir de 3 000 m | 500 |

La prime de 500 remplace celle de 150. Une découverte est unique par personnage, catégorie et identifiant stable. Les cols donnent un tampon. Les exploits ne doublent aucune prime.

**Exemple de recette** • 5 km, 500 m de D+, 500 ml sous le plafond, un refuge et un sommet inédit sous 3 000 m donnent 50 + 100 + 50 + 50 + 150 = **400 gouttes**. La même sortie répétée donne 200. Un aller-retour sur la limite du refuge ne recrédite rien.

## Refuge, boutique et sac

Reprendre la [détection existante](../crates/pyren3d-terrain/src/sortie/sim/refuges.rs) à 30 m avec sortie au-delà de 40 m. Un refuge fermé ou d’ouverture inconnue donne son tampon, mais ne propose aucun achat. Distinguer sa fiche de la boutique. Au chargement d’une sauvegarde dans un refuge ouvert, autoriser la réouverture manuelle de la boutique sans simuler une nouvelle arrivée.

| Offre de départ | Prix en gouttes |
| --- | ---: |
| Remplissage quand l’eau est disponible | 0 |
| Barre / gel / repas sur place | 10 / 15 / 30 |
| Flasque de 500 ml / haut technique / chaussures de trail | 50 / 75 / 100 |
| Veste / bâtons / couche chaude | 200 / 300 / 400 |
| Crampons / piolet | 600 / 800 |

Associer chaque article à une référence compatible du catalogue avant publication du jeu. Masquer les références manquantes. Vérifier que la flasque et le matériel requis pour le trajet de test restent disponibles. Les variantes plus légères peuvent coûter davantage. Présenter masse, usage, effet simulé et différence de poids du sac avant achat. Ne jamais compter deux fois une masse ou un bénéfice.

- **Possédé** • Disponible dans la réserve commune aux refuges ouverts, sans poids transporté.
- **Emporté** • Dans le sac ou sur le personnage, avec sa masse. Les transferts avec la réserve se font au refuge.
- **Équipé** • Emporté et en usage suivant les règles du moteur. Porter une veste et la ranger ont des effets thermiques différents. Conserver les temps de manipulation.

Débiter et livrer en une seule opération. Refuser un solde insuffisant, un doublon de matériel durable ou une référence indisponible. Un consommable disparaît à l’utilisation. Boire, manger et remplir suivent les règles du simulateur.

**Repos et échec** • Au refuge ouvert, le repos gratuit clôt la sortie, affiche le bilan et initialise une nouvelle sortie avec le profil actualisé. Conserver l’inventaire et ses quantités. En cas de blocage ou d’abandon, proposer un retour confirmé au dernier refuge ouvert visité, sinon au départ. Conserver gains acquis et consommations, sans créditer le trajet de retour. Aucun joueur ne doit rester bloqué faute de gouttes.

## Carnet, exploits et rencontres

À l’écran, garder fréquence et zone cardiaques, solde, altitude, distance et D+. Révéler les alertes du moteur quand elles appellent une décision. Le carnet regroupe athlète, sac, état physique, passeport, exploits et bilan. Toutes les actions doivent être accessibles au toucher. Les notifications se regroupent sans interrompre la marche.

Pour un sommet ou un col, exiger un passage au sol à moins de 25 m horizontalement et 15 m verticalement du repère. Pour un lac, utiliser la rive à moins de 25 m, en excluant les sites sans géométrie exploitable du total disponible. Vérifier les tolérances sur le relief affiché. Pour la faune, reprendre une observation validée par le journal. Ne pas importer les découvertes des autres modes.

**30 exploits proposés** • Chaque seuil donne un exploit unique. Les compteurs sont cumulés sauf mention contraire.

| Famille | Conditions | Nombre |
| --- | --- | ---: |
| Distance | 1, 10, 50, 100 et 250 km | 5 |
| Dénivelé | 500, 1 000, 5 000 et 10 000 m de D+ | 4 |
| Sommets | 1, 3 et 5 sommets distincts, premier 3 000 | 4 |
| Découvertes | Premier refuge, lac et col, puis 3 refuges distincts | 4 |
| Faune | 1, 3 et 5 espèces observées | 3 |
| Effort simulé | Entrer en Z5, tenir 15 minutes continues en Z2, faire 10 km en une sortie sans dépasser Z2 | 3 |
| Maîtrise | 1 000 m de D+ en une sortie, sommet avec moins de 1 kg emporté, rang 5 en montée, rang 5 en endurance | 4 |
| Social | Rencontre, premier duo accepté, sommet en duo | 3 |

Vérifier que les effectifs du massif permettent chaque seuil. Sinon, ajuster la liste avant publication. Les zones sont celles du personnage fictif.

Réutiliser les règles de visibilité et les limites de présence. Une rencontre demande deux aventuriers visibles à moins de 30 m pendant 10 secondes. Pour le sommet commun, chacun valide le sommet pendant le même duo actif, à moins de 60 secondes d’écart. Accepter une nouvelle visite pour cet exploit. Sans confirmation du partenaire, conserver la réussite solo. Ne diffuser ni profil physiologique ni inventaire. Proposer le rang de montée et le nombre de sommets sur la fiche publique uniquement si le joueur active ce partage.

Les cordées physiques, le matériel collectif et les voies exigeant plusieurs joueurs restent pour la V2. La V1 doit permettre de terminer toutes les ascensions seul.

## Sauvegarde et réalisation

Proposition V1 • Une sauvegarde locale versionnée par visiteur ou compte sur cet appareil. Afficher cette limite avant de commencer. Séparer les espaces lors d’une connexion ou déconnexion. Pas de transfert automatique entre identités, de classement économique ni de synchronisation entre appareils.

1. Isoler les règles dans un module Rust Aventure à créer. Le navigateur transmet les actions et affiche les résultats. Conserver une version des règles et un identifiant de sortie avec le dernier pas traité.
2. Enregistrer ensemble position, scénario et horloge, état physiologique de reprise, dernier refuge, compteurs, profil actif, sac, réserve, solde, fractions, découvertes et exploits. Exclure les invitations et positions des autres joueurs.
3. Écrire après achat, observation, exploit, repos et toutes les 15 secondes en mouvement. Prévenir les écritures concurrentes entre onglets. En cas d’échec, garder la dernière sauvegarde valide et signaler la progression non enregistrée. Ne jamais confirmer un achat non enregistré.
4. À la reprise, restaurer le dernier état complet sans recalculer les gains. Si une version est illisible, préserver la copie et proposer une récupération explicite. La sauvegarde locale reste modifiable par le joueur.

## Découpage et recette

| Lot | Démonstration attendue |
| --- | --- |
| 1. Première sortie | Sur ordinateur et téléphone, atteindre un refuge ouvert sans profil personnel, acheter une flasque avec les gains du trajet et reprendre après fermeture. Vérifier la séparation avec Contemplatif et Course. |
| 2. Optimisation | Comparer deux sacs sur un même parcours, à météo, profil et intensité identiques. Vérifier le poids affiché, les fatigues et les différences d’allure. Refuser un passage sans matériel, puis le franchir avec le kit compatible. |
| 3. Progression | Tester chaque seuil juste avant et à égalité, la récupération après repos, les fractions de gouttes, le calcul des 400 gouttes et la répétition du trajet. Vérifier que les pas refusés ne rapportent rien. |
| 4. Persistance | Interrompre un achat, rejouer un événement, ouvrir deux onglets puis changer de compte. Vérifier solde, quantités, état de fatigue et absence de doublons. |
| 5. Monde partagé | Avec deux sessions de test, vérifier visibilité, invitation, sommet commun et perte de connexion. En solo, vérifier que les passages restent accessibles. |

Avant de figer les prix, mesurer le temps jusqu’au premier achat, le nombre de sorties pour obtenir crampons et piolet et le gain par minute de plusieurs stratégies, dont une tenue trop chaude. Le premier refuge doit permettre au minimum l’achat de la flasque. Si une stratégie domine tous les terrains, ajuster les règles d’Aventure et conserver les résultats de référence du simulateur Course.
