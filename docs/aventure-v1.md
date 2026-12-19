# Hérisson · Aventure V1

**Spécification produit consolidée.** Les 29 décisions définissent la cible pour la Maladeta. Le [jeu actuel](../PRODUCT.md) en fournit une partie des mécanismes. Les prix, profils, seuils d’équilibrage et exemples de voies restent à tester. Les mentions « Proposition » signalent les arbitrages suggérés lors de la consolidation. La photographie est hors V1. Les règles du jeu ne constituent pas des conseils sportifs ou d’alpinisme.

Pour démarrer le développement, voir les [lots jouables, risques et coûts](aventure-livraison.md). Pour tester une règle, voir les [scénarios de recette](#découpage-et-recette).

## Le premier choix du joueur

Depuis La Besurta, le joueur fait face à l’Aneto. Il part en sous-vêtements, sans équipement et sans argent. Il marche vers un refuge, gagne ses premières gouttes de sueur et découvre ce que lui coûte une montée. Au refuge, il peut acheter une flasque pour aller plus loin ou économiser pour des bâtons. Plus tard, il revient avec des crampons pour franchir un passage qui lui résistait.

**Critère de réussite de la V1** • Sur le même versant, le joueur peut expliquer pourquoi sa deuxième tentative se passe différemment. Le bilan distingue l’effet de son allure, de son sac et de ses aptitudes. Un joueur qui ignore les détails du modèle doit pouvoir atteindre le premier refuge et y acheter un objet utile.

**Premier achat en 5 à 10 minutes réelles.** Sur le trajet suggéré, un débutant qui suit le GPS doit pouvoir acheter une flasque avec les gouttes gagnées en chemin et à l’arrivée. Le joueur reste libre d’économiser ou de partir ailleurs. Aucun délai minimal ne bloque la boutique.

## Deux modes d’exploration indépendants

Sur ordinateur et téléphone, proposer **Contemplatif** et **Aventure** comme deux entrées distinctes du menu. Renommer l’activité libre Découverte en Contemplatif dans les menus, les aides et les libellés accessibles. Conserver sa clé interne `libre`, les liens existants et les préférences. Préserver le [panneau de recherche d’itinéraires](decouverte.md), Course, Rejeu et les compétitions.

| Choix du joueur | Contemplatif | Aventure |
| --- | --- | --- |
| Départ et déplacement | Accès immédiat sans profil, téléportation libre, pilotage manuel et GPS | Départ ou reprise à la position sauvegardée, pilotage manuel et GPS, sans téléportation libre |
| Temps et conditions | Vitesse réglable jusqu’à ×50, heure et météo personnalisables | Déplacements et effort à ×3,25, soleil et météo à l’heure réelle du massif |
| Accès au terrain | Exploration sans contrainte de fatigue, de matériel ou de cordée | Physiologie, matériel et cordées selon les passages |
| Progression | Aucune progression de personnage | Gouttes, aptitudes, inventaire, passeport et exploits persistants |

**Changer de mode.** En quittant Aventure, enregistrer la sortie et appliquer les règles de déconnexion si le personnage était encordé. En Contemplatif, les déplacements, observations et rencontres ne modifient jamais la partie Aventure. Au retour, restaurer le personnage, son sac et sa position enregistrée, puis actualiser les conditions du massif. Conserver séparément les réglages de Contemplatif.

## Entrée et monde ouvert

**Rythme commun ×3,25.** Les déplacements et l’effort physiologique avancent à ×3,25 pour tous, même en solitaire. Conserver les pas de simulation d’une seconde et cumuler les fractions de pas. Les gains liés à l’effort utilisent les pas validés une seule fois. Aucun joueur ne peut modifier la vitesse commune.

**Soleil et météo en temps réel.** La date et l’heure réelles du massif déterminent la position du soleil, le cycle jour/nuit et la [météo](meteo.md) au point où se trouve le personnage. Le rendu et la physiologie utilisent les mêmes conditions actuelles. Échantillonner la météo à l’heure réelle, y compris à la reprise, sans avancer dans les prévisions au rythme de l’effort. Une pause ou un repos individuel ne décale ni le soleil ni la météo.

**Services des refuges gardés.** La boutique, la réserve personnelle, le remplissage d’eau et le repos fonctionnent en libre-service 24 h/24, toute l’année. Les repas chauds et la présence du gardien suivent les périodes de gardiennage. Le tableau des expéditions reste consultable à toute heure. Deux joueurs au même refuge au même instant voient les mêmes services.

- Proposer « Commencer » puis « Reprendre ». Utiliser La Besurta comme départ et tester La Rencluse comme première destination. Pour la recette uniquement, utiliser un scénario estival déterministe où le chemin est praticable sans matériel. Vérifier ce trajet sur les données du jeu avant de le retenir. Si le site est indisponible, sélectionner un autre refuge gardé accessible à pied et l’indiquer avant le départ.
- **Proposition pour le premier départ.** Utiliser le parking de La Besurta, distinct de la cabane voisine. Ne rien attribuer à l’apparition. Vérifier la faisabilité avec le profil initial, sans matériel, dans les conditions du moment. Si aucune approche depuis le parking ne convient, proposer avant la création un départ testé plus proche d’un refuge gardé, hors de sa zone de sortie de 40 m. Ce choix initial ne permet aucun déplacement à la reprise. Tester le froid et la nuit sans changer la météo commune.
- Montrer le nom, la direction et la distance du refuge. L’objectif est facultatif. La carte et la caméra restent libres. Seul le personnage au sol progresse. Les déplacements manuels et guidés suivent le même rythme ×3,25 et les mêmes règles de progression. Aucun gain par déplacement de caméra, saut de position, pause, rejeu, accélération individuelle ou simple écoulement du temps en l’absence du joueur. Sur terrain accessible en solo, les pas joués sans connexion rapportent les mêmes gains individuels qu’en ligne.
- Le terrain décide du passage. En cas de refus, conserver la dernière position valide, indiquer le matériel requis et permettre de rebrousser chemin. Aucun sommet ne demande un niveau arbitraire.

### Déplacement manuel et navigation GPS

Reprendre les [commandes de Contemplatif, anciennement Découverte](trail.md) et son [guidage sur les sentiers](../crates/pyren3d-viewer/src/app_destination.rs).

- Diriger le personnage au clavier ou au joystick tactile. Pour lancer le guidage ou changer de destination, cliquer ou toucher le terrain sur la carte ou dans la vue 3D. Afficher la distance, le D+ restant et le temps réel estimé à ×3,25.
- Suivre automatiquement le trajet. Laisser le joueur gérer l’intensité, l’eau, l’alimentation et le matériel. Regarder autour de soi ou consulter le carnet ne change pas la destination.
- Permettre de suspendre et reprendre le guidage. Toute commande manuelle de direction reprend immédiatement la main et annule le trajet. Prévoir aussi une action d’annulation tactile et la touche Échap.
- Appliquer les mêmes contrôles de franchissement à chaque pas, y compris hors sentier et lors d’un trajet direct si le réseau est discontinu. Arrêter le personnage devant un obstacle infranchissable ou une décision obligatoire. Expliquer le motif et attendre une action. Le GPS ne permet ni de franchir un passage interdit ni de choisir un multiplicateur individuel.

### Exploration nocturne

**Lumière du massif.** Faire varier progressivement la visibilité avec la hauteur du soleil, la phase et la position de la Lune, la couverture nuageuse et la lumière réfléchie par la neige. Utiliser l’heure réelle du massif plutôt que la plage horaire fixe de Course. Éclairer les refuges d’une lumière chaude visible à distance lorsque le relief le permet. Montrer les faisceaux des autres joueurs selon leur position, leur orientation et la puissance choisie.

**Première nuit.** Le personnage commence sans frontale. Même par ciel couvert et sans Lune, conserver assez de lumière ambiante pour distinguer le sentier et rejoindre le premier refuge. Vérifier que le trajet suggéré ne comporte aucun passage exigeant une frontale. Le relief et les autres contraintes de franchissement restent actifs.

**Progression.** Quand la visibilité baisse, réduire l’allure possible et augmenter le risque de chute via le moteur d’imprévus, une seule fois. Pour chaque passage technique concerné, indiquer l’éclairage minimal sur le GPS avant le départ. Si la lumière devient insuffisante, arrêter la progression avant l’obstacle et proposer de régler la frontale, de changer la batterie ou de rebrousser chemin.

**Frontales.** Reprendre les deux modèles fictifs du [catalogue de compétition](../crates/pyren3d-viewer/race-catalog.js) et la [gestion des batteries](evenements-course.md). Les autonomies ci-dessous correspondent au temps simulé.

| Modèle chargé | Éco | Standard | Puissant | Rechange compatible | Prix en gouttes |
| --- | ---: | ---: | ---: | --- | ---: |
| Compacte, 90 g | 12 h | 4 h | 1 h | 3 piles AAA, 36 g | 75 |
| Endurance, 125 g | 24 h | 8 h | 2 h | Batterie Endurance, 55 g | 250 |

La première charge est comprise. Chaque seconde simulée allumée consomme de la charge, même de jour ou à l’arrêt. À ×3,25, 4 minutes réelles d’utilisation continue consomment 13 minutes d’autonomie au mode choisi. Afficher l’autonomie réelle estimée et avertir à 20 %. Changer de puissance conserve la charge restante. À zéro, le faisceau s’éteint. La pause du jeu et l’absence du joueur suspendent la consommation. Reprendre la charge exacte après sauvegarde, sans recharge gratuite au départ suivant.

## Une seule simulation de performance

Chaque pas validé de [Sortie](sortie.md) fournit le déplacement, le temps, l’effort et les changements physiologiques. Aventure consomme ces résultats une fois. Les calculs de prévision, les tentatives bloquées et les rafraîchissements de l’interface ne créent aucun gain. En manuel comme au GPS, le pilotage donne une direction. Le moteur détermine la distance réellement parcourue selon l’effort, la pente et le sac. Ne jamais ajouter au résultat une seconde avance issue du déplacement libre.

**Trois mesures du temps.** Le calendrier local du massif pilote les conditions et les services. Le temps réel de jeu actif pilote la sieste et le sommeil. Les délais collectifs de 180 et 60 secondes utilisent l’heure du serveur. Fermer le jeu déclenche les règles de déconnexion. Le temps simulé à ×3,25 pilote la physiologie, les batteries, les chronos et les compteurs d’effort. Une minute active d’aptitude ou de sueur correspond à 60 secondes simulées en mouvement. Une pause individuelle arrête le jeu personnel, sans suspendre un délai collectif.

| Existant à reprendre | Travail propre à Aventure |
| --- | --- |
| [Intensité et allure](intensite-allure.md), [fatigues](../crates/pyren3d-terrain/src/physio/performance.rs) cardio, jambes, bras, mentale, digestive et thermique | Fournir le profil du personnage et expliquer les facteurs limitants au bilan |
| [Sac](sac.md), [hydratation](hydratation.md), [vêtements](vetements.md) | Alimenter le sac depuis les biens acquis et décompter les consommables |
| [Catalogue et effets du terrain](terrain-equipements.md), [franchissement](materiel.md) | Associer prix et disponibilité aux références, vérifier les effets en déplacement libre |
| [Refuges](refuges.md), [observations de faune](../crates/pyren3d-viewer/src/app_fauna.rs) | Ouvrir la boutique et attribuer les premières découvertes |
| [Présence](../crates/pyren3d-terrain/src/multiplayer/mod.rs) et [duo](../crates/pyren3d-terrain/src/multiplayer/duo.rs) | Étendre les invitations aux cordées de 2 à 4 joueurs et valider les ascensions communes |

### Création du personnage

Au premier « Commencer », proposer un aperçu 3D sur ordinateur et téléphone. Le joueur choisit un prénom ou un pseudonyme, une morphologie masculine ou féminine, la couleur de peau, la coupe et la couleur des cheveux, la pilosité et la couleur des sous-vêtements. Chaque choix se voit immédiatement sur l’avatar. Proposer une apparence par défaut pour pouvoir partir rapidement. Préciser avant validation que le nom choisi sera visible des autres joueurs en multijoueur.

**Équité au départ.** Les choix esthétiques modifient uniquement le rendu. Toutes les morphologies utilisent le même profil physique initial, les mêmes règles de déplacement et les mêmes capacités de portage. La taille et la masse utilisées par le simulateur restent celles du profil de référence. Commencer pieds nus et en sous-vêtements, sans équipement attribué par la personnalisation.

**Récompenses visuelles.** Certains exploits peuvent débloquer des accessoires purement esthétiques. Exemple proposé pour la V1, une casquette après la première visite des quinze sommets légendaires distincts. Attribuer le déblocage une seule fois et le conserver après reprise. Une apparence ne modifie ni le poids, ni la protection thermique, ni les aptitudes. Elle ne remplace jamais un équipement requis et ne masque pas un équipement actif comme la frontale.

### Un seul personnage par compte

Chaque compte possède un seul aventurier. Après sa création, proposer « Reprendre » sur tous les appareils. Conserver ses aptitudes, son inventaire, son passeport et l’historique de ses expéditions d’une sortie à l’autre. Les copies locales et les versions en conflit représentent la même aventure. Elles ne constituent pas des emplacements de personnages supplémentaires.

**Changer d’apparence.** Dans chaque refuge gardé, proposer gratuitement « Modifier mon apparence » en libre-service. Prévisualiser les changements, puis valider ou annuler. Conserver l’identité du personnage, sa progression et ses équipements. Synchroniser les changements validés sur les autres appareils et actualiser l’avatar visible des partenaires.

**Recommencer l’aventure.** Séparer cette action de la personnalisation. Présenter le personnage concerné et les éléments qui seront perdus, puis demander deux confirmations distinctes. La première confirme le souhait de recommencer. La seconde valide explicitement le remplacement définitif. Annuler à l’une ou l’autre étape conserve la partie intacte.

Après validation, ouvrir la création d’un nouvel aventurier sans transférer les gouttes, objets, aptitudes acquises, exploits, cosmétiques débloqués, passeport ou historique. Préserver le compte, les données de Course et les préférences de Contemplatif. Pour un compte synchronisé, confirmer le remplacement côté serveur et attribuer un nouvel identifiant à l’aventure. Une ancienne copie hors connexion ne peut ni restaurer automatiquement le personnage précédent ni écraser son successeur.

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

Afficher immédiatement le rang acquis et appliquer le nouveau profil au réveil après un sommeil complet au refuge. Conserver les compteurs excédentaires. Pour la VO₂ max, tester un gain de 1 après 1, 3, 6, 10 heures actives puis aux seuils triangulaires suivants, plafond de 55. Comparer au profil de référence sur le même trajet avant de figer ces valeurs. Si le cumul des neuf scores faibles rend le départ impraticable, relever le score initial commun.

## Imprévus dynamiques

Reprendre le [moteur d’événements de course](evenements-course.md) et ses seuils réalistes comme base de calibration. En Aventure, faire varier les risques selon les choix du joueur et les conditions du passage. Écarter le multiplicateur général ×3. Dans les menus de Course et Compétition, renommer le réglage « Aventure » en « Imprévus renforcés ». Conserver sa valeur interne `eventMode=aventure`, ses probabilités et la lecture des anciennes courses.

| Épisode du jeu | Variables à exploiter | Travail V1 |
| --- | --- | --- |
| Ampoule | Distance, humidité, chaussures portées | Étendre l’incident existant au choix des chaussures et au départ pieds nus |
| Crampe | Fatigue des jambes, pente, effort et endurance | Reprendre le calcul existant et tenir compte du dénivelé cumulé sans compter deux fois la fatigue |
| Chute légère | Technicité, vitesse, descente, pluie, fatigue et visibilité | Compléter les facteurs existants par la technicité du terrain et la vitesse effective |
| Troubles digestifs | Alimentation, intensité et assimilation | Réutiliser les décisions digestives et leurs effets sur les réserves |
| Hypothermie ou coup de chaleur | État thermique, durée d’exposition, vent, humidité et vêtements | Ajouter deux épisodes à partir du bilan thermique du personnage |
| Mal aigu des montagnes | Altitude, vitesse d’ascension et acclimatation simulée | Ajouter un suivi de l’exposition récente distinct de l’aptitude permanente en altitude |

**Pendant la sortie.** Signaler les facteurs de risque sur lesquels le joueur peut agir. Par exemple, à l’entrée d’une descente technique sous la pluie, proposer de réduire l’intensité. Conserver une part d’aléatoire pour les incidents qui en dépendent. Les épisodes thermiques et d’altitude suivent l’état simulé et des seuils de jeu à calibrer. Ces effets fictifs ne constituent pas un diagnostic médical.

Afficher le motif de chaque épisode, les réactions possibles et leurs effets prévus sur l’allure, le temps ou les réserves. Suspendre le guidage si une décision est obligatoire. En cordée, communiquer aux partenaires uniquement le besoin de ralentir ou de s’arrêter. Consigner le choix et ses effets dans le bilan. Réutiliser les limitations et les règles de secours existantes sans appliquer deux fois la même pénalité.

**Boutique.** Prévoir des pansements anti-ampoules, une trousse de soins, une couverture de survie, de la crème solaire et des boissons électrolytiques. Définir pour chaque article sa masse, son prix, ses usages et son effet de jeu avant mise en vente. Une action reste possible sans achat, par exemple ralentir, s’arrêter ou faire demi-tour.

**Reprise.** Évaluer les événements sur les pas simulés validés, indépendamment de la fréquence d’affichage. Sauvegarder la graine, les épisodes en cours et les décisions déjà appliquées. Une prévision ou un rechargement ne doit ni relancer un tirage ni consommer un objet supplémentaire.

## Gouttes de sueur

Sur les pas en mouvement, cumuler 10 gouttes par kilomètre, 20 par 100 m de D+ et 10 par 100 ml de sueur simulée. Plafonner la part de sueur à 10 gouttes par minute active, calculée sur chaque pas. Garder les fractions en unités fixes entre sessions et ne rendre dépensables que les gouttes entières. Utiliser les pertes brutes, indépendamment de l’eau bue. La chaleur et les vêtements ne doivent pas faire de la surchauffe la stratégie dominante.

| Rareté du lieu | Première visite | Gouttes |
| --- | --- | ---: |
| Commun | Lac, refuge, gîte ou cabane | 50 |
| Peu commun | Col | 100 |
| Rare | Sommet sous 3 000 m | 150 |
| Épique | Sommet à partir de 3 000 m hors sélection emblématique | 500 |
| Légendaire | Sommet emblématique du catalogue | 1 000 |

Attribuer une seule prime par personnage et identifiant de lieu, avec le tampon dans la même transaction. La sélection emblématique est prioritaire sur l’altitude. L’Aneto rapporte donc 1 000 gouttes et compte aussi pour l’exploit du premier 3 000. Une nouvelle visite, un changement de rareté ou une synchronisation ne redonne aucune prime de découverte. Conserver séparément les 50 gouttes par première observation d’une espèce. Les exploits ne doublent aucune prime.

**Exemple de recette** • 5 km, 500 m de D+, 500 ml sous le plafond, un refuge et un sommet inédit sous 3 000 m donnent 50 + 100 + 50 + 50 + 150 = **400 gouttes**. La même sortie répétée donne 200. Un aller-retour sur la limite du refuge ne recrédite rien.

## Refuge, boutique et sac

Reprendre la [détection existante](../crates/pyren3d-terrain/src/sortie/sim/refuges.rs) à 30 m avec sortie au-delà de 40 m. Attribuer le tampon indépendamment du gardiennage. Dans un refuge gardé, autoriser la réouverture manuelle de la boutique après une reprise sans simuler une nouvelle arrivée. Les cabanes et refuges non gardés conservent leurs services existants.

Pour les repas chauds, consulter le [calendrier du refuge](refuges.md) à l’heure locale réelle du massif au moment de la commande. Hors horaires, hors saison ou si l’ouverture est incertaine, indiquer le motif et ne rien débiter. Laisser les barres et gels en vente. Présenter le libre-service comme une règle propre au jeu, distincte des informations pratiques du refuge réel.

### Les gardiens conseillent les aventuriers

Dans chacun des six refuges gardés, le gardien aide le joueur à choisir et à préparer sa prochaine sortie. Dès la première arrivée, proposer « Demander conseil » si le gardien est présent et orienter vers ses recommandations écrites sinon. Le joueur peut aussi consulter le tableau des expéditions, suivre son propre itinéraire ou repartir immédiatement. Aucune mission obligatoire, échéance quotidienne ou série de connexions.

**Dialogues sans IA en V1.** Proposer des questions prédéfinies et des réponses rédigées à l’avance, avec des variantes propres à chaque gardien et à sa spécialité. Le jeu sélectionne les répliques localement selon la situation et insère les valeurs calculées par le simulateur. Aucun modèle génératif, aucune saisie libre ni service de conversation à financer. Les visites et exploits du carnet suffisent à personnaliser les retrouvailles.

| Question proposée | Réponse et action possible |
| --- | --- |
| Que me conseilles-tu aujourd’hui ? | Proposer une sortie adaptée et ouvrir sa fiche. |
| Suis-je prêt pour ce sommet ? | Comparer les exigences de la voie au groupe, au sac et au temps de jour restant. Proposer une autre voie si nécessaire. |
| Que manque-t-il dans mon sac ? | Signaler les objets manquants et distinguer ceux déjà possédés dans la réserve des articles à acheter. |
| Comment progresser ? | Relier la dernière sortie à une aptitude et suggérer un objectif. |
| Qui cherche un partenaire ? | Consulter les annonces actives du tableau. Si le réseau est indisponible, le signaler. |
| Quels animaux puis-je observer ici ? | Présenter les espèces possibles dans le secteur sans promettre de rencontre. |

Avec les données déjà disponibles sur l’appareil, le dialogue reste utilisable hors connexion. Si une donnée manque, utiliser une réplique prévue pour ce cas sans inventer de durée, de condition météo ni de partenaire.

**Conseil personnalisé.** Partir du refuge actuel, des lieux déjà visités et des envies du joueur. Réutiliser la [recherche de parcours](preparation-course.md) et le simulateur avec le profil fictif, la fatigue, le sac, la lumière restante et les conditions du massif. Le gardien explique pourquoi il propose un objectif, ce qui pourrait poser problème et comment adapter le projet. Si une voie exige une cordée ou du matériel manquant, proposer également un itinéraire réalisable maintenant. Si aucune voie ne convient, le dire et suggérer du repos ou une nouvelle préparation. Ces conseils concernent uniquement les conditions simulées dans le jeu.

> « Tu as encore les jambes lourdes et tu es seul. Pour le sommet, il te manque un partenaire. Tu veux voir le lac que tu n’as pas encore découvert ou chercher quelqu’un pour demain ? »

**Proposition de disponibilité.** Le gardien reçoit les joueurs aux horaires des repas du jeu, de 7 h inclus à 21 h exclu, pendant les périodes de gardiennage confirmées. En dehors de ces horaires, hors saison ou si sa présence est incertaine, le tableau reste accessible 24 h/24 avec les recommandations écrites du refuge. Recalculer les conditions à la consultation et au départ. Distinguer une estimation ancienne d’une information à jour.

### Tableau des expéditions

Chaque fiche indique l’objectif, la difficulté, la distance, le D+, la durée estimée en temps de jeu réel à ×3,25, la météo, la visibilité, les équipements requis et manquants, l’effectif nécessaire et les gouttes à gagner. Le joueur peut épingler une proposition dans le carnet, lancer le GPS vers un lieu ou abandonner l’objectif sans frais. Une observation animale reste une rencontre possible, sans position garantie.

| Exemples de propositions selon le contexte | Prime indicative en gouttes |
| --- | ---: |
| Découvrir un lac voisin | 50 |
| Observer un isard | 75 |
| Rejoindre un autre refuge | 150 |
| Gravir un premier 3 000 | 300 |
| Cumuler 1 500 m de D+ en une sortie | 400 |
| Gravir l’Aneto en cordée | 1 000 |

**Proposition de règlement des primes.** Afficher le montant total encore accessible avant d’épingler un objectif. Traiter en une seule écriture la découverte, les objectifs satisfaits et le versement, avec des identifiants stables par personnage, objectif et cible.

- Si une expédition épinglée avant le passage récompense la même découverte, verser le maximum des primes applicables. Pour un premier isard, verser 75 gouttes avec l’objectif ou 50 sans lui. Pour une première arrivée à l’Aneto en cordée avec l’objectif correspondant, verser 1 000 gouttes au total pour cette découverte.
- Marquer la découverte réglée dans les deux cas. Épingler ensuite l’objectif, changer de tableau, revisiter ou synchroniser ne donne aucun complément. Une expédition autonome telle que 1 500 m de D+ garde son propre identifiant et sa prime unique.
- Ajouter séparément les gains d’effort et le [bonus de première ascension encordée](#récompenses-communes). Ce bonus reste à calibrer. Un exploit seul ne verse rien.

**Recrutement.** Un joueur peut publier volontairement son projet sur le tableau pour rechercher des partenaires. Composer l’annonce avec des champs prédéfinis pour la destination, le lieu de rendez-vous, le départ envisagé et les places disponibles. Ne publier ni diagnostic de fatigue, ni inventaire, ni position en direct. Permettre de retirer l’annonce. Les participants se rejoignent sur place et suivent les règles de formation de la cordée. Une annonce ne réserve aucun équipement et ne crée aucune prime supplémentaire.

### Catalogue commun et spécialités locales

Les six [refuges gardés](../crates/pyren3d-viewer/assets/refuges.geojson) proposent les mêmes articles essentiels à prix identiques, avec des stocks illimités. Prévoir une référence de base pour chaque besoin obligatoire, y compris le portage et l’encordement. Une variante exclusive peut améliorer la préparation sans devenir indispensable pour atteindre le refuge qui la vend. Les horaires des repas chauds restent inchangés.

Chaque boutique propose aussi des références vendues uniquement sur place. Rattacher chaque exclusivité à un seul identifiant de refuge. Répartition proposée pour le jeu, à distinguer de l’offre réelle des établissements.

| Refuge | Spécialité des exclusivités |
| --- | --- |
| La Rencluse | Équipement de départ et trail |
| Portillon | Alpinisme et matériel technique |
| Cap de Llauset | Ultra-trail et nutrition |
| Vénasque | Randonnée et autonomie |
| Maupas | Équipement ultraléger |
| Hospice de France | Protection thermique |

Avant la première visite, masquer la spécialité et les références exclusives dans le carnet et les résultats de recherche. Au premier tampon, révéler la liste complète et les prix dans la fiche du refuge. La consultation à distance permet de préparer une sortie. L’achat exige la présence au refuge vendeur. Une fois acquis, l’article rejoint l’inventaire personnel et peut être déposé ou repris dans tout refuge gardé.

| Offre commune de départ | Prix en gouttes |
| --- | ---: |
| Remplissage d’eau au refuge gardé | 0 |
| Barre / gel / repas chaud sur place | 10 / 15 / 30 |
| Flasque de 500 ml / haut technique / chaussures de trail | 50 / 75 / 100 |
| Frontale compacte / Endurance | 75 / 250 |
| Rechanges compatibles | À calibrer |
| Veste / bâtons / couche chaude | 200 / 300 / 400 |
| Crampons / piolet | 600 / 800 |
| Baudrier individuel / corde collective | À calibrer |

Ajouter au catalogue le baudrier et la corde avec leurs masses, leurs représentations 3D et la longueur utile de la corde. Associer chaque article à une référence compatible du catalogue avant publication du jeu. Masquer les références manquantes. Vérifier que la flasque et le matériel requis pour le trajet de test restent disponibles. Les variantes plus légères peuvent coûter davantage. Présenter masse, usage, effet simulé et différence de poids du sac avant achat. Ne jamais compter deux fois une masse ou un bénéfice.

- **Possédé** • Disponible dans la réserve personnelle accessible depuis tous les refuges gardés, sans poids transporté.
- **Emporté** • Dans le sac ou sur le personnage, avec sa masse. Les transferts avec la réserve se font au refuge.
- **Équipé** • Emporté et en usage suivant les règles du moteur. Porter une veste et la ranger ont des effets thermiques différents. Conserver les temps de manipulation.

**Achats définitifs.** Avant confirmation, afficher le prix, le solde restant et la mention « Achat définitif ». Autoriser l’annulation avant validation. Une fois l’achat enregistré, aucun retour, remboursement ou rachat par un refuge. Le joueur peut conserver son ancien équipement dans sa réserve et le réutiliser librement. Le matériel durable reste la propriété du personnage qui l’a acheté. Il ne peut être donné, troqué ou revendu entre joueurs. Les gouttes ne sont pas transférables.

Débiter et livrer en une seule opération. Refuser un solde insuffisant, un doublon de matériel durable ou une référence indisponible. Un consommable disparaît à l’utilisation. Boire, manger et remplir suivent les règles du simulateur.

### Capacité et choix du sac

Le personnage commence sans sac, avec deux mains libres. Il peut acheter, remplir et utiliser sa première flasque de 500 ml en la tenant dans une main. La paire de bâtons en exige deux. Avant de changer d’équipement, indiquer ce qu’il faut ranger et où le placer.

| Portage | Capacité | Prix proposé en gouttes |
| --- | ---: | ---: |
| Sans sac | Deux mains, aucun volume intérieur | 0 |
| Ceinture de trail | 2 L | 75 |
| Gilet de trail | 5 L | 200 |
| Gilet d’ultra-trail | 12 L | 500 |
| Sac de randonnée | 20 L | 800 |
| Sac d’alpinisme | 35 L | 1 500 |
| Sac d’expédition | 50 L | 2 500 |

Reprendre les gilets de 5 et 12 L du [catalogue](../crates/pyren3d-viewer/donnees/catalogue-equipements.v1.json). Compléter les références manquantes avant leur mise en vente. Pour chaque modèle, indiquer masse à vide, volume utile, stabilité en course, poches pour flasques, compatibilité avec une poche à eau et fixations disponibles pour les bâtons, les crampons et le piolet.

- **Poids.** Compter une fois le sac vide, les objets, les vêtements portés et l’eau restante. Le poids influe sur l’effort. Réutiliser le [coût du ballottement](terrain-equipements.md) au-delà de 80 % de remplissage en tenant compte de la stabilité du modèle.
- **Volume.** Attribuer à chaque article un volume de rangement vérifié ou calibré pour le jeu. Accepter le remplissage à capacité exacte. Afficher le dépassement en litres et refuser le rangement au-delà. Réserver l’estimation globale de 1,6 L/kg du simulateur aux prévisions. Les règles de capacité propres à Aventure ne modifient pas Course.
- **Emplacements.** Chaque objet a un seul emplacement. Un vêtement porté, un objet en main ou un outil accroché à une fixation compatible ne consomme aucun volume intérieur. Le ranger exige de la place. Si le sac est plein, conserver la veste sur le personnage et expliquer comment libérer de la place. Vérifier aussi les emplacements lors d’un don, d’un changement de sac ou de porteur en cordée.
- **Préparation au refuge.** Afficher le poids total, les litres libres et les emplacements occupés avant confirmation. Permettre de déposer le surplus dans la réserve. Sauvegarder plusieurs configurations nommées avec le modèle, les références, les quantités souhaitées et les emplacements. À leur rappel, signaler les manques et incompatibilités avant tout transfert. Une configuration ne recrée ni eau ni consommable et ne déclenche aucun achat automatique.

### Se reposer et se ravitailler

Les trois formes de repos sont gratuites. La sieste et le sommeil sont disponibles à toute heure dans les refuges gardés. Leurs durées sont propres à Aventure et laissent les [règles de sommeil de Course](sommeil-ultra.md) inchangées.

| Action | Durée réelle | Effet sur le personnage et la sortie |
| --- | --- | --- |
| S’arrêter en chemin ou au refuge | Libre | Le personnage reste immobile et récupère naturellement selon le simulateur. La sortie continue. La mise en pause du jeu, elle, fige les compteurs du personnage. |
| Faire une sieste | 30 secondes | Réduire la fatigue mentale et la somnolence. Poursuivre la même sortie avec les aptitudes actuelles. |
| Dormir au refuge | 2 minutes | Au réveil, effacer les six fatigues et la somnolence, sécher les vêtements, clôturer la sortie et afficher le bilan. Appliquer les progrès acquis et commencer une nouvelle sortie au même refuge. |

Le repos ne procure ni eau ni calories. Les apports déjà consommés continuent à être assimilés. Manger restaure progressivement les réserves selon le repas et boire réhydrate selon la quantité absorbée. Au changement de sortie, conserver les réserves énergétiques, le bilan hydrique, la digestion en cours, les quantités du sac et le niveau des contenants. Le remplissage reste une action distincte.

Afficher le temps restant sans appliquer le multiplicateur ×3,25 aux deux comptes à rebours. La météo, le soleil et les horaires du refuge suivent l’heure réelle. Une mise en pause ou une fermeture du jeu suspend le décompte. À la reprise, continuer à partir du temps restant enregistré. Appliquer les effets de fin une seule fois, sans attribuer de gouttes ni d’expérience pour le temps de repos.

### Secours en montagne

Un passage refusé laisse le choix de rebrousser chemin ou de changer de matériel. Le joueur peut aussi appeler les secours volontairement. Avant confirmation, afficher la destination et le coût exact. Annuler la demande laisse la sortie intacte. Lorsque le [moteur constate un abandon physiologique](abandon-ultra.md) après échec de la récupération imposée, déclencher le secours et expliquer la cause dans le bilan.

**Coût du secours** • Sauf pour le repli impossible après la déconnexion d’un partenaire, prélever 20 % des gouttes gagnées depuis le dernier départ, primes de découverte comprises. Arrondir à l’entier inférieur et limiter le débit au solde disponible. Les achats ne diminuent pas les gains bruts servant au calcul. Aucun solde négatif, aucune dette et aucun minimum requis. Pour 400 gouttes gagnées, le secours coûte 80 gouttes si le solde le permet, 30 s’il en reste 30 et zéro si le portefeuille est vide.

- Ramener le personnage au dernier refuge gardé visité ou, avant le premier refuge, au point de départ. Le transport ne valide aucun lieu, exploit, gain ou distance.
- Conserver le matériel, les achats, les aptitudes, l’expérience, les découvertes et les exploits. Les consommables utilisés restent consommés. Le bilan détaille la cause, le débit et les besoins de récupération.
- Clôturer la sortie sans effacer la fatigue ni appliquer les progrès réservés au sommeil. Exiger une récupération avant le prochain départ. **Proposition contre les blocages.** À chaque destination de secours, y compris au refuge, garantir après récupération de quoi repartir à zéro goutte et sans provisions. Limiter cette aide au personnage secouru, sans objet transférable, crédit de gouttes ou remplissage automatique du sac.
- Enregistrer ensemble le retour, le débit, le bilan et le statut de sortie secourue. Une reprise ou une nouvelle tentative de synchronisation ne doit jamais facturer deux fois le même secours. Le départ suivant remet à zéro le compteur des gains de sortie.

Dans le carnet, afficher le nombre de secours, les sorties terminées sans assistance et la plus longue distance parcourue en une sortie achevée sans secours.

## Apparence 3D de chaque référence

Chaque référence du [catalogue](../crates/pyren3d-viewer/donnees/catalogue-equipements.v1.json) possède sa propre représentation 3D, y compris les variantes d’un même produit. Relier le visuel à l’identifiant stable de l’article. Reproduire les caractéristiques visibles de la variante, notamment sa silhouette, ses proportions, ses couleurs et ses détails distinctifs. Les modèles peuvent partager des composants. Par exemple, les flasques de 250 et 500 ml doivent conserver leurs volumes et leurs embouts respectifs.

- **Boutique et inventaire.** Examiner l’article en 3D avant l’achat. Prévisualiser les pièces portables sur son personnage sans modifier le sac, les performances ou le solde. Les consommables ont leur propre représentation dans ces vues.
- **En montagne.** Partir pieds nus et en sous-vêtements. Étendre le [rendu des tenues](../crates/pyren3d-viewer/src/outfit.rs) pour afficher les références réellement visibles selon leur emplacement. Une veste rangée ne reste pas sur le torse. Un piolet passe du sac à la main. Le contenu intérieur du sac et la réserve restent invisibles.
- **En multijoueur.** À l’apparition et lors des changements de tenue, transmettre le nom public du personnage, les paramètres visuels de son avatar et les identifiants et emplacements des articles visibles. Garder les accessoires non portés et le profil physiologique privés. Conserver les détails de près et simplifier les modèles à distance. Charger à la demande les visuels nécessaires à la scène et à la boutique.

## Carnet, exploits et rencontres

À l’écran, garder fréquence et zone cardiaques, solde, altitude, distance et D+. Révéler les alertes du moteur quand elles appellent une décision. Le carnet regroupe athlète, sac, état physique, passeport, exploits et bilan. Toutes les actions doivent être accessibles au toucher. Les notifications se regroupent sans interrompre la marche.

### Carte progressive et historique personnel

Le relief 3D reste visible dans son intégralité, sans brouillard de guerre. La carte et les étiquettes du paysage se complètent au fil de l’exploration.

| Repères | Visibilité dans Aventure |
| --- | --- |
| Relief, sentiers, refuges, gîte et cabanes | Dès le départ |
| 15 sommets emblématiques | Noms et positions dès le départ |
| Autres sommets, lacs, cols et points d’eau | Repères individuels révélés à l’identification |
| Zones d’observation animale | Après une observation validée, indiquer le secteur de la rencontre sans suivre l’animal en direct |

**Repérer et visiter.** La recherche et les étiquettes respectent la progression personnelle. Les points d’eau et zones d’observation restent en dehors des 624 lieux du passeport. Conserver les alertes de franchissement même lorsque le nom du lieu reste inconnu.

| État du lieu | Carte et passeport |
| --- | --- |
| Inconnu | Aucun marqueur nominatif sur la carte, silhouette dans le passeport. |
| Identifié | Marqueur avec nom et altitude disponible, sans tampon. Les refuges et sommets visibles au départ commencent dans cet état. |
| Visité | Marqueur complété et tampon daté après validation du passage physique. |

Une visite directe suffit même sans repérage préalable. Seule la première visite sur place attribue la prime du lieu. Identifier un lieu ne valide ni exploit de visite ni surface explorée. Conserver l’état le plus avancé en cas de nouveau signalement ou de reprise.

**Quatre façons d’identifier un lieu.**

1. **Proximité.** Révéler les repères proches du personnage avec un rayon de détection à calibrer par type de lieu, distinct du rayon de visite.
2. **Jumelles.** Depuis la position du personnage, viser un repère visible et confirmer son identification. Le zoom de la carte ou la caméra libre ne remplace pas cette action.
3. **Gardiens.** Une réponse ou une proposition d’expédition peut révéler un lieu précis du secteur. Consulter le tableau ne dévoile pas tous les repères du massif.
4. **Joueurs.** Ajouter « Montrer ce lieu » aux interactions prédéfinies. Le joueur choisit un repère déjà connu et le destinataire accepte de l’ajouter à sa carte. Partager uniquement ce repère, sans trace, tampon ni révélation des autres découvertes.

**Jumelles disponibles en refuge.** Intégrer les trois références au catalogue, à l’aperçu 3D et au calcul du poids transporté. Les valeurs suivantes servent à l’équilibrage initial.

| Modèle | Grossissement | Masse | Prix en gouttes |
| --- | ---: | ---: | ---: |
| Compactes | ×4 | 150 g | 150 |
| Randonnée | ×8 | 350 g | 400 |
| Observation | ×12 | 650 g | 900 |

Reprendre les [contrôles de visibilité de la faune](../crates/pyren3d-viewer/src/app_fauna.rs) depuis les yeux du personnage. Le grossissement aide à distinguer un lieu, un animal ou un passage technique à distance. Le relief, les arbres, le brouillard, la météo et la luminosité limitent l’observation. Afficher les contraintes simulées d’un passage reconnu sans autoriser son franchissement. Pour une espèce, une observation directe validée aux jumelles peut donner la prime du journal animalier. Une indication reçue d’un gardien ou d’un joueur ne compte jamais comme observation.

**Couche « Mes explorations ».** Permettre de masquer ou d’afficher les chemins parcourus, une carte de chaleur des secteurs les plus fréquentés, les sommets gravis et les refuges visités. Depuis le carnet, sélectionner une expédition passée pour isoler sa trace et consulter son bilan. Ces informations restent privées. Partager un fantôme ne publie pas l’historique complet.

**Territoire exploré.** Afficher séparément le pourcentage de terrain parcouru et le taux de remplissage du passeport. Calcul proposé pour la V1, diviser le nombre de cellules distinctes traversées au sol par le nombre de cellules explorables du massif sur une grille fixe commune à tous les appareils. Calibrer la taille des cellules sur le terrain jouable. Repasser au même endroit renforce la carte de chaleur sans augmenter la surface explorée. Compter une visite par cellule et par expédition pour éviter de surpondérer les arrêts.

Enregistrer uniquement les segments réellement parcourus en Aventure, en manuel ou au GPS. Ne jamais relier par une ligne un départ et une arrivée de secours. Exclure les mouvements de caméra, les traces importées, les fantômes, les partenaires et les autres modes. Synchroniser les traces par expédition sans recompter les segments après une reprise hors connexion.

### Passeport du massif

Inclure les **624 lieux** recensés dans les données de cette branche. Le décompte doit suivre les versions du catalogue. Les parkings servent au départ des sorties et la faune conserve son propre journal.

| Source | Lieux à collectionner |
| --- | --- |
| [Sommets](../data/peaks.geojson) | 428, dont 15 emblématiques identifiés par `catalog` |
| [Cols et rives](../crates/pyren3d-viewer/assets/discover-places.geojson) | 82 cols et 98 lacs |
| [Refuges](../crates/pyren3d-viewer/assets/refuges.geojson) | 6 refuges gardés, 9 cabanes et 1 gîte |

Présenter dans le passeport chaque lieu encore inconnu en silhouette, sans masquer le relief correspondant dans le monde 3D. À la première visite, révéler sa fiche et apposer un tampon avec le nom, la rareté et la date réelle. Afficher la progression par famille et rareté. Sur chaque fiche, conserver le nombre de visites, le meilleur temps depuis un même point de départ et les partenaires de cordée présents lors des visites confirmées. Comparer les temps simulés de sorties sans secours. Une pause, une reprise ou plusieurs pas sur place ne constituent pas une nouvelle visite.

**Validation géographique.** Construire les zones à partir des données du jeu et les vérifier automatiquement avant publication. Employer des identifiants stables de type et numéro OSM. Distinguer l’altitude affichée, qui détermine la rareté des sommets ordinaires, de la hauteur du terrain utilisée pour valider la visite.

- Pour chaque sommet ou col, calculer une position accessible sur un relief de référence commun à tous les appareils. Tester le passage au sol dans un rayon de 25 m avec un écart vertical maximal de 15 m sur ce même relief, indépendamment du détail graphique affiché. Déduire du relief les altitudes manquantes et signaler les estimations. Trois sommets du catalogue actuel n’ont pas d’altitude affichée.
- Pour chaque lac, détecter l’approche à moins de 25 m de la rive. Pour les refuges, gîtes et cabanes, réutiliser les seuils d’entrée et de sortie du refuge. Valider uniquement les déplacements au sol du personnage en Aventure. Une sélection sur la carte ne suffit pas.
- Signaler toute zone introuvable, inaccessible ou ambiguë entre deux lieux proches. Corriger le point de validation ou la géométrie avant livraison pour que toute la collection soit réalisable. Conserver les découvertes lors d’une correction de coordonnées.
- Pour la faune, reprendre une observation validée par le journal. Ne pas importer les découvertes des autres modes.

### Exploits et rencontres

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
| Social | Rencontre, première cordée formée, premier sommet en cordée | 3 |

Vérifier que les effectifs du massif permettent chaque seuil. Sinon, ajuster la liste avant publication. Les zones sont celles du personnage fictif.

## Records et classements mondiaux

**Participation facultative.** Chaque aventurier conserve ses records personnels dans le carnet, y compris hors connexion. Un joueur connecté peut choisir de publier ses performances vérifiées. Désactiver la publication par défaut et permettre de retirer ses résultats publics. Ne jamais conditionner une récompense, une ascension ou la progression à cette participation.

**Livre d’or de chaque sommet.** Afficher le nombre d’ascensions publiques vérifiées, le nombre d’aventuriers distincts, le record mondial du jeu, le record personnel et le rang du joueur si son résultat est classé. Distinguer visuellement un record personnel hors ligne d’un résultat public. Une revisite valide compte comme ascension supplémentaire, mais seul le meilleur chrono de chaque concurrent apparaît dans le classement correspondant.

| Classement | Règle de comparaison |
| --- | --- |
| Ascension d’un sommet | Même point de départ et même sommet. Distinguer les départs de La Besurta et de La Rencluse pour l’Aneto. |
| Segment | Même tronçon identifié, même sens, mêmes points de contrôle franchis dans l’ordre. |
| Cordée | Tableau distinct du solo. Chronométrer du départ du premier à l’arrivée du dernier membre de la cordée validée. Publier le résultat collectif avec l’accord de tous. |
| Endurance | Distance maximale et D+ maximal en une expédition sans secours, dans deux tableaux distincts. |
| Exploration | Nombre d’ascensions par sommet, nombre de sommets distincts et pourcentage du passeport complété sur une même version du catalogue. |

**Chronométrage brut.** Classer les tentatives par temps simulé écoulé entre les points de contrôle, arrêts en jeu compris. Aucun coefficient de correction lié à la météo, à la saison ou à l’équipement. Les secours et déplacements instantanés ne peuvent établir un record.

**Proposition pour le chrono collectif.** Pour un classement de cordée, mesurer côté serveur le temps réel écoulé entre le départ du premier et l’arrivée du dernier, multiplié par 3,25, arrêts compris. Exiger un effectif inchangé et vérifiable sur ce tronçon. Une cordée recomposée peut valider l’ascension selon les règles de passage sans obtenir de chrono public sur le tronçon déjà commencé.

**Classement général et filtres.** Afficher par défaut toutes les conditions pour le sommet ou le segment choisi, en conservant la séparation entre solo et cordée. Combiner les filtres ci-dessous. Sélectionner d’abord les tentatives admissibles, puis retenir le meilleur temps de chaque concurrent et recalculer les rangs. Distinguer « Meilleur temps de la sélection » du record général.

| Filtre | Règle proposée |
| --- | --- |
| Saison et période | Utiliser la date réelle de départ du chrono dans le massif. Proposer saison, année, mois et semaine. |
| Météo | Conserver les conditions simulées rencontrées sur le parcours. Une sortie commencée au sec puis sous la pluie apparaît dans le filtre pluie et porte la mention « Conditions variables ». |
| Enneigement | Calculer la part de la distance chronométrée parcourue sur neige ou névé. Ne pas assimiler la glace nue à la neige. |
| Luminosité | Distinguer jour, nuit et parcours mixte selon les conditions lumineuses enregistrées. |
| Itinéraire et cordée | Filtrer par voie empruntée et par effectif de la cordée validée. |

**Fiche de performance.** Afficher le chrono brut, la distance, le D+, la voie, la période, les plages de température et de vent, la part enneigée, la luminosité et l’effectif. Le joueur peut choisir de montrer le poids de son sac au départ, masqué par défaut. Conserver les conditions de la tentative sans les recalculer avec la météo du jour. Signaler les données manquantes et exclure la tentative uniquement des filtres qui en dépendent.

**Validation côté serveur.** Vérifier l’état de départ du personnage, les temps de passage, les déplacements, les conditions et le respect des règles d’équipement et de cordée avant publication. Une sauvegarde synchronisée ou un temps déclaré par le client ne suffisent pas. Une tentative hors connexion ou invérifiable reste personnelle. Dédupliquer les résultats par tentative et calculer les statistiques publiques uniquement à partir des réussites vérifiées et publiées. Afficher le pseudonyme et la performance sans exposer la trace détaillée, le profil physiologique ou le contenu du sac.

### Fantômes personnels et publics

Avant une ascension ou un segment, proposer « Courir avec un fantôme » depuis le carnet ou le classement. L’option est désactivée par défaut. Choisir une seule référence parmi les tentatives enregistrées pour le même départ, la même arrivée et le même sens.

- **Personnel.** Sélectionner son record ou sa dernière tentative. Les traces personnelles disponibles sur l’appareil restent utilisables hors connexion.
- **Public.** Sélectionner le record mondial du jeu ou une autre performance vérifiée si son auteur a explicitement partagé la trace. Publier un chrono laisse le partage du fantôme désactivé. En l’absence de trace partagée, afficher le chrono sans inventer de trajectoire.
- **Confidentialité.** Ne partager que les positions du tronçon chronométré et leurs temps relatifs. Exclure les autres parties de la sortie, le profil, le sac et les données des partenaires. Permettre de retirer le fantôme sans retirer le chrono. Retirer le résultat public désactive aussi son fantôme.

**Affichage.** Au franchissement du départ, lancer la silhouette translucide sur la chronologie de la tentative de référence, arrêts compris. Le fantôme suit le temps simulé écoulé du joueur, sans adapter sa performance historique à la météo actuelle. Indiquer l’avance ou le retard au dernier point de passage commun, par exemple « 42 s d’avance ». Si les voies divergent, suspendre la comparaison jusqu’au prochain repère commun. Masquer le fantôme à tout moment sans interrompre la sortie.

**Intégration.** Réutiliser les points horodatés du [fantôme GPX](fantome.md) et l’interpolation du [rejeu](../crates/pyren3d-terrain/src/trail_mode/replay.rs). Ajouter la conservation des traces des tentatives jouées et le rendu simultané du fantôme dans Aventure. Une prévision ou un GPX importé ne constitue pas un record. À la reprise, retrouver la référence au temps écoulé de la tentative, ou continuer sans elle si elle est indisponible.

La silhouette est visible uniquement sur l’appareil du joueur. Elle n’émet aucune position multijoueur, ne compte pas comme rencontre ou partenaire et ne déclenche ni prime ni validation de passage. Les conditions actuelles de franchissement restent applicables au joueur.

## Monde partagé

**Au lancement.** Dimensionner Aventure pour **10 joueurs actifs simultanément** au maximum dans le même massif, y compris au même refuge. Les dix doivent pouvoir se déplacer, se voir et interagir. Adapter pour Aventure le [plafond actuel de huit émetteurs](../crates/pyren3d-terrain/src/multiplayer/spec.rs). Une session qui ne peut que recevoir les positions des autres joueurs ne compte pas comme un joueur actif dans le test.

### Architecture évolutive

- **Proposition pour les dix premiers joueurs.** Réutiliser Supabase Realtime avec un canal privé commun à Aventure. Adapter la fréquence des positions et le détail des avatars selon la distance et l’affluence. Donner la priorité aux partenaires de cordée. Préserver les préférences de visibilité et les interactions de proximité. Vérifier la fluidité et le coût avec le [test de charge](aventure-livraison.md#test-de-charge).
- Séparer la diffusion des déplacements de la sauvegarde Supabase et de la confirmation des actions partagées. Isoler le transport réseau des règles du jeu pour pouvoir le remplacer sans toucher aux personnages ni à leur progression.
- **Évolution vers 100 joueurs simultanés.** Lorsque la fréquentation le justifiera, tester une diffusion par secteurs ou un relais dédié. Vérifier les rencontres aux frontières, sans doublon ni rupture de cordée. Cette étape pourra intervenir après le lancement.

### Rencontres et coopération

Une rencontre demande deux aventuriers visibles à moins de 30 m pendant 10 secondes. Ne diffuser ni profil physiologique ni inventaire. Proposer le rang de montée et le nombre de sommets sur la fiche publique uniquement si le joueur active ce partage.

### Gestes et messages prédéfinis

En V1, ouvrir une roue d’interactions au clavier ou au toucher. Afficher le destinataire avant l’envoi. Choisir entre les aventuriers visibles à proximité (rayon proposé de 30 m) et les seuls membres de la cordée active. Permettre d’annuler sans envoyer. Aucun texte libre ni canal vocal.

| Famille | Exemples de messages |
| --- | --- |
| Rencontres | « Salut ! », « Bien joué ! », « Merci ! », « On s’encorde ? » |
| Coordination | « Attends-moi », « Suis-moi », « Ralentis », « Faisons une pause », « Je prends la tête ? », « Faisons demi-tour », « Attention, danger ! » |
| Besoins | « J’ai besoin d’eau », « Je n’ai plus de nourriture », « Je suis épuisé », « J’ai besoin d’aide » |

Afficher brièvement le geste ou le pictogramme accompagné du texte. Transmettre un identifiant de message autorisé et afficher la traduction fournie dans la langue du destinataire, sans service externe. Limiter les répétitions et permettre de masquer les messages d’un joueur. Ne pas rejouer les messages après une reconnexion.

Une demande exprime une intention. Elle ne déclenche jamais à elle seule une invitation acceptée, un transfert, un changement de premier de cordée ou un appel aux secours. Les besoins sont déclarés volontairement par le joueur et ne révèlent aucune mesure du simulateur.

### Cordées de 2 à 4 joueurs dès la V1

**Formation.** Étendre les invitations en duo aux groupes de deux à quatre aventuriers. Les partenaires se rejoignent sur place sans téléportation. Chacun accepte l’invitation et équipe un baudrier. Le groupe doit emporter au moins une corde. Vérifier la proximité, les équipements et la longueur disponible avant de confirmer l’encordement. Une simple invitation acceptée ne donne aucun droit de passage.

**Déplacement.** Afficher la corde entre voisins et identifier le premier de cordée. Répartir la longueur utile de la corde entre les intervalles du groupe. Quand un brin se tend, ralentir le joueur qui creuse l’écart puis limiter son déplacement pour respecter la longueur disponible. Laisser les autres se rapprocher à leur rythme. Chacun garde son intensité et sa fatigue. Permettre de changer de premier à l’arrêt avec l’accord du remplaçant. La simulation détaillée des chutes, des ancrages et des forces de tension reste hors V1.

**Entraide.** Répartir temporairement le portage du matériel collectif sans changer de propriétaire et compter chaque masse une seule fois chez le porteur effectif. Limiter les dons à l’eau et à la nourriture, sans céder les contenants ni recevoir de contrepartie. Autoriser ces dons à proximité, avec accord des deux joueurs. Vérifier les quantités et la capacité du destinataire. Enregistrer chaque don une seule fois pour les deux inventaires, y compris si la confirmation réseau arrive deux fois.

### Difficulté des voies et évolution des glaciers

**Décider par passage et par période.** Fonder les exigences du jeu sur les voies réelles du massif. Deux itinéraires d’un même sommet peuvent demander des équipements différents le même jour. Sur une même voie, la période, l’étendue du glacier effectivement traversé et l’état de sa surface peuvent faire varier séparément le matériel individuel et l’obligation de s’encorder. Ni la rareté du tampon ni l’altitude du sommet ne déterminent ces exigences.

1. **Documenter la voie.** Localiser les passages déterminants et les variantes sur le relief du jeu. Renseigner leur source, sa date, la pente, les difficultés rocheuses, l’exposition et les obstacles glaciaires documentés. Vérifier les approches alternatives avant de réserver un sommet entier. Une voie absente du catalogue ne constitue pas un contournement automatique.
2. **Actualiser l’emprise glaciaire.** Le [modèle actuel](materiel.md) traite les polygones de glacier OpenStreetMap comme de la glace permanente. Pour Aventure, conserver un contour daté par glacier et intégrer les nouveaux relevés validés. Recalculer les portions de chaque voie qui coupent ce contour, leur longueur, leur pente et les possibilités de contournement. Un glacier plus petit peut encore barrer tout un passage. Ne pas déduire le besoin de corde de sa seule superficie.
3. **Simuler la surface.** À partir de la date réelle du massif, de l’altitude, de l’exposition et de la [météo](meteo.md) récente, distinguer neige saisonnière, névé, glace découverte et rocher. La neige peut masquer le glacier ou dépasser son contour. Sa fonte ne signifie pas que la glace a disparu. Conserver la dernière emprise connue en l’absence de nouveau relevé. Afficher la date des données et signaler les conditions estimées.
4. **Évaluer deux exigences indépendantes.** Réutiliser la [matrice de matériel](../crates/pyren3d-terrain/src/physio/materiel.rs) pour les crampons et le piolet. Déterminer séparément l’encordement d’après les obstacles documentés qui restent sur le tracé et les conditions simulées. Un névé peut demander du matériel sans imposer de corde. Un passage rocheux exposé peut rester réservé à une cordée après la fonte. Une donnée manquante ne lève pas une exigence existante.

**Affichage proposé.** Résumer la difficulté du passage le plus contraignant de la voie choisie. Les effectifs minimaux sont des règles de coopération du jeu à tester. Ils ne constituent pas une cotation d’alpinisme.

| Niveau de jeu | Accès sur cette voie |
| --- | --- |
| Randonnée | Solo, sans matériel technique obligatoire |
| Haute montagne | Solo possible avec le matériel indiqué |
| Alpinisme | Cordée de 2 à 4 et matériel indiqué |
| Expédition | Cordée de 3 à 4 et matériel indiqué |

**Exemple de référence, Aneto.** [Montaña Segura](https://montanasegura.com/subir-al-aneto-con-seguridad/) distingue les voies du Portillón Superior, de l’Ibón del Salterillo et de Coronas. Leurs traversées glaciaires diffèrent et le Puente de Mahoma constitue une difficulté distincte. Comparer les voies dans le jeu sur neige puis sur glace découverte. Les [relevés historiques de l’Aneto](https://zenodo.org/records/7472185) permettent de tester des géométries de différentes années. Ils ne décrivent pas les conditions du jour. Le jeu ne doit pas servir à décider de la sécurité d’une course réelle.

### Accès au sommet et contrôles

- **Sommet réservé.** Dès la V1, plusieurs sommets exigent une cordée. Si au moins une approche est praticable et que toutes les approches praticables nécessitent un encordement, afficher « Cordée obligatoire » avec l’effectif minimal et le motif sur la carte, dans le GPS et dans le passeport, même sur une silhouette. Une difficulté permanente commune à toutes les voies peut maintenir cette obligation toute l’année. Si les conditions seules l’imposent, réévaluer l’accès à leur évolution. La liste des voies et leurs zones de contrôle restent à valider sur le terrain 3D.
- **Passage réservé.** Si une seule voie praticable permet encore l’accès en solitaire, laisser cette voie ouverte au joueur correctement équipé. Indiquer où se trouve l’obstacle sur les autres voies. Un sommet sans voie praticable est signalé inaccessible dans les conditions simulées, même en cordée.
- **Contrôle continu.** Montrer les exigences avant le départ et avertir le joueur de tout changement en chemin. Partager la même version du terrain et des conditions entre joueurs. Vérifier chaque segment parcouru, y compris au GPS et hors sentier. Une cordée ne remplace ni les crampons ni le piolet requis. Si les exigences augmentent, arrêter la progression avant le passage concerné et permettre le repli sans retirer les visites acquises. Vérifier le franchissement des passages requis avant d’attribuer le sommet, même si la zone du tampon chevauche leur entrée.

### Déconnexion d’un partenaire

**Pendant 3 minutes réelles.** Dès la perte de liaison constatée, maintenir le personnage à sa dernière position confirmée et arrêter la cordée, y compris le GPS. Afficher à tous le même compte à rebours de 180 secondes, indépendant du rythme ×3,25. Les partenaires peuvent boire, manger et gérer leur équipement. Aucun remplaçant automatique ne pilote le personnage absent. S’il revient avant l’échéance, il retrouve sa place et sa position. Reprendre la marche après vérification des membres et du matériel.

**À l’expiration du délai.** Libérer la place du joueur absent. Recalculer l’ordre, la longueur disponible et le matériel effectivement présent. Si le premier manque, désigner un nouveau premier. Le matériel porté par l’absent reste avec lui.

**Proposition pour le matériel collectif.** Pendant l’absence, conserver séparément propriétaire et porteur. L’article reste indisponible pour les autres tant que le serveur ne confirme pas la fin du portage. À la fin du portage, restituer une seule fois l’article à la réserve de son propriétaire, sans le faire apparaître sur le terrain. Retirer simultanément sa masse chez le porteur. Régler les prêts avant de remplacer un personnage.

1. Continuer si les partenaires encore encordés respectent le minimum du passage, deux ou trois selon la voie, et disposent du matériel requis.
2. Permettre à un aventurier déjà sur place de rejoindre le groupe par invitation, avec les mêmes contrôles de proximité et d’équipement. Ne lui attribuer aucun franchissement antérieur.
3. Si la cordée ne remplit plus les conditions, permettre le repli le long du trajet parcouru jusqu’au dernier point accessible en solo. Cette exception autorise uniquement la sortie de la zone réservée. Elle ne permet ni de poursuivre l’ascension ni de valider le sommet.
4. Si le repli est impossible, proposer aux partenaires bloqués un retour de secours gratuit. Afficher le motif et un débit de zéro goutte avant confirmation. La déconnexion d’un partenaire ne déclenche jamais à elle seule un secours payant.

**Reconnexion tardive.** Ne pas réintégrer automatiquement le joueur ni le déplacer auprès d’une cordée qui a progressé. À sa dernière position confirmée, vérifier les possibilités de reformer une cordée sur place ou de se replier. Une sauvegarde ou une position hors ligne ne suffit jamais à valider un passage collectif.


### Récompenses communes

Confirmer l’ascension quand les membres de la même cordée active atteignent chacun la zone du sommet après les passages requis, avec au plus 60 secondes réelles entre le premier et le dernier. Conserver pour chaque participant la date et les partenaires dans l’historique, apposer le tampon collectif et attribuer les exploits concernés.

**Proposition en cas d’interruption.** Interrompre la validation dès la perte de liaison ou un changement d’effectif. Ouvrir une nouvelle fenêtre lors de la première présence confirmée au sommet après revalidation du groupe. Vérifier de nouveau les passages de chacun. Aucun temps déconnecté ne valide l’ascension.

Chaque joueur reçoit sa prime de découverte individuelle une seule fois. Prévoir un bonus de gouttes distinct pour la première ascension encordée de chaque sommet par personnage, à calibrer. Une revisite peut ainsi donner le tampon collectif sans répéter la prime de découverte. En l’absence de confirmation collective, une visite individuelle reste valable uniquement pour un sommet accessible en solo.

## Sauvegarde et réalisation

### Sauvegarde locale et synchronisation Supabase

- **Visiteur.** Jouer en solo sans compte et reprendre sur le même navigateur. Utiliser un compte connecté pour rejoindre le monde partagé. Signaler que la suppression des données locales entraîne la perte de cette partie.
- **Compte connecté.** Conserver une copie locale et synchroniser le personnage via le [compte Supabase](supabase-auth.md). Seul son propriétaire peut lire ou modifier la sauvegarde distante. Séparer les données par compte et isoler la partie visiteur. À la déconnexion, masquer la copie du compte et suspendre ses envois.
- **Première connexion.** Si le compte est vide, proposer de rattacher le personnage visiteur avec confirmation. Sinon, présenter les deux personnages et proposer par défaut de reprendre celui du compte. Conserver alors la partie visiteur dans son espace local. Pour remplacer le personnage du compte par celui du visiteur, appliquer la même double confirmation que pour un nouveau départ. Ne jamais fusionner les deux progressions.
- **Perte de réseau.** En cordée, appliquer la procédure de déconnexion avant toute reprise en solo. Hors cordée, poursuivre la partie sur le terrain disponible accessible en solo, enregistrer les actions localement et reprendre les envois au retour du réseau sous la même identité. Afficher « Enregistré sur cet appareil », « Synchronisé » ou « Conflit à résoudre ». Un second appareil ne peut reprendre que la dernière version reçue par le serveur. Hors ligne, indiquer l’âge des dernières conditions disponibles et conserver les restrictions connues sur les passages.

**Proposition pour la réouverture hors ligne.** Après un premier chargement réussi, conserver ensemble une version compatible de l’application, du moteur et du terrain local nécessaire à la reprise. Afficher la disponibilité de cette zone. Si des ressources manquent, préserver la sauvegarde et indiquer ce qui exige une reconnexion. Ne jamais créer une partie vide à la place. Distinguer ce cas d’une simple coupure en cours de jeu.

### Écriture et reprise

1. Isoler les règles dans un module Rust Aventure à créer. Le navigateur transmet les actions et affiche les résultats. Conserver la version du format et des règles, l’identifiant de sortie, le dernier pas traité, la fraction de pas restante et la révision distante de départ.
2. Enregistrer ensemble identifiant de l’aventure, nom du personnage, apparence, accessoires débloqués et portés, position, horodatage réel du dernier pas, durée simulée, état physiologique complet, graine et état des imprévus, actions en cours dont le type de repos et sa durée restante, dernier refuge gardé visité, compteurs, profil actif, sac et emplacements, état de la frontale, puissance, charge et rechanges, configurations nommées, réserve, solde, fractions, gains bruts de la sortie, statut et motif du secours, dernier point de repli accessible en solo, statistiques d’autonomie, fiches du passeport, repères révélés, historique des traces par expédition, progression territoriale, découvertes, exploits, records personnels, référence du fantôme actif, objectif épinglé, progression et primes d’expédition déjà attribuées. Exclure les invitations et positions des autres joueurs.
3. Écrire localement en une transaction après achat, identification, observation, exploit, apparition ou résolution d’un imprévu ou secours, au début et à la fin de chaque sieste ou sommeil, et toutes les 15 secondes en mouvement ou pendant un repos chronométré. Tenter aussi une écriture lors du passage en arrière-plan. Prévenir les écritures concurrentes entre onglets. Confirmer l’achat après enregistrement local durable du débit et de l’objet. Une copie en mémoire seule ne suffit pas. Si cette écriture échoue, conserver l’état précédent et avertir le joueur.
4. Regrouper les changements pour espacer les envois au serveur. Demander une synchronisation après les étapes importantes, à la sortie du mode et sur action « Synchroniser maintenant » avant de changer d’appareil. N’afficher « Synchronisé » qu’après confirmation de la dernière version. Réessayer un envoi interrompu sans rejouer les transactions.
5. Contrôler la révision côté serveur à chaque écriture. Si deux appareils ont progressé depuis la même révision, préserver les deux copies et proposer un choix explicite avec date, position, durée de sortie et solde. Une différence d’heure entre appareils ne doit jamais provoquer un écrasement automatique.
6. À la reprise, restaurer le personnage au dernier pas enregistré, puis actualiser le soleil et la météo à l’heure réelle sans créditer l’absence. Si une version est illisible, préserver la copie et proposer une récupération explicite. La copie locale reste modifiable par le joueur. Aucun classement économique en V1.

### Actions partagées et conflits

**Proposition de synchronisation.** Distinguer trois niveaux de validation.

| Action | Preuve nécessaire | En cas de coupure ou de conflit |
| --- | --- | --- |
| Achat, découverte et progression personnelle en solo | Écriture locale durable et identifiant d’action | Continuer sur le terrain disponible. Garder les deux versions si leurs révisions divergent. |
| Don, changement de porteur, passage et récompense de cordée | Comptes en ligne, révisions réconciliées et confirmation du serveur | Suspendre la confirmation. Redemander le résultat de la même action sans la recréer. |
| Résultat public ou fantôme partagé | Départ et déroulement vérifiables côté serveur, consentements requis | Conserver la performance personnelle. Une synchronisation tardive ne la rend pas publiable. |

Pour les opérations communes, le serveur vérifie les quantités disponibles, la place et les participants. Il enregistre dans une transaction un identifiant unique, les mouvements des deux inventaires ou le résultat commun et les révisions concernées. Après une réponse perdue, restituer le résultat enregistré. Le choix d’une ancienne copie personnelle ne peut annuler une opération commune confirmée, recréer un don ou rétablir un partage retiré. Si la réconciliation automatique est impossible, isoler la copie divergente et présenter les conséquences du choix avant confirmation.

## Découpage et recette

Le [plan de livraison](aventure-livraison.md) précise les dépendances, les hypothèses à valider et les conditions de passage. Chaque scénario décrit un résultat attendu. Les tests qui impliquent un autre lot utilisent d’abord un état de test reproductible, puis sont rejoués avec les composants réels avant livraison.

### A. Marcher et reprendre

| Scénario | Démonstration attendue |
| --- | --- |
| **A1** Modes indépendants | Ouvrir un ancien lien vers l’activité libre et vérifier l’arrivée en Contemplatif. Quitter une montée Aventure, se téléporter au sommet en Contemplatif, régler ×50 et changer l’heure et la météo. Reprendre Aventure au même endroit sur la montée, à ×3,25, avec les conditions réelles, sans gain, tampon ni modification du sac. Vérifier les préférences au retour en Contemplatif. |
| **A2** Guidage | Sur ordinateur et téléphone, définir puis remplacer une destination depuis les deux vues. Suspendre, reprendre et repasser en manuel. Sur un même tracé à effort identique, comparer les gains et la fatigue des deux pilotages. Vérifier le même refus de passage sans équipement, même en trajet direct. |
| **A3** Horloges | En 4 minutes réelles de marche, vérifier 780 pas simulés d’une seconde et 4 minutes d’évolution solaire et météo. Dans un refuge gardé en saison, tester 20 h 59, 21 h puis 7 h. Vérifier la fermeture puis la réouverture des repas et du dialogue. Hors saison, conserver le tableau et les quatre services permanents. |
| **A4** Interruption | À météo de test et commandes identiques, comparer une marche continue et la même marche interrompue au milieu d’un pas. Comparer position, fractions de temps, physiologie, tirages et gains au même pas. Refaire le test à deux fréquences d’affichage et avec une absence réelle. Aucun rattrapage de l’effort au retour. |

### B. Gagner sa première flasque

| Scénario | Démonstration attendue |
| --- | --- |
| **B1** Première sortie | Sur ordinateur et téléphone, atteindre un refuge gardé de nuit sans profil personnel, acheter une flasque avec les gains du trajet et du tampon, la remplir et boire sans sac visible ou comptabilisé, ouvrir la réserve, se reposer et reprendre après fermeture de l’application. Vérifier que le profil et le sac de Course restent intacts. |
| **B2** Progression | Tester chaque seuil juste avant et à égalité, la récupération après repos, les fractions de gouttes, le calcul des 400 gouttes et la répétition du trajet. Vérifier que les pas refusés ne rapportent rien. |
| **B3** Repos | À zéro goutte, comparer arrêt, sieste de 30 secondes et sommeil de 2 minutes réelles. Reprendre à mi-sommeil sur un autre appareil après synchronisation. Vérifier un seul bilan, l’application unique des aptitudes, le séchage et l’absence de remplissage automatique ou de gains pendant le repos. |
| **B4** Secours | Annuler puis confirmer un appel volontaire. Déclencher aussi un abandon physiologique. Tester 400 gouttes gagnées avec des soldes de 400, 30 et 0, puis 4 gouttes gagnées avec un solde de 100. Attendre des débits de 80, 30, 0 et 0. Vérifier la reprise sans double débit et la possibilité de repartir après récupération avant le premier refuge. |
| **B5** Départ sans ressources | Tester jour, nuit couverte et accès hivernal bloqué sur le trajet initial. Aucun tampon à l’apparition. Vérifier un départ praticable et un premier achat en 5 à 10 minutes sur le parcours de référence. À zéro goutte après secours au refuge, récupérer puis repartir sans achat, dette ni don possible de l’aide. |
| **B6** Versement unique | Sans objectif, une première observation d’isard verse 50 gouttes. Rejouer sur une autre partie avec l’objectif épinglé, attendre 75 au total. Tester une double livraison du même événement et un objectif épinglé après coup. Aucun supplément. Refaire avec le tableau du lot F. |

### C. Reprendre hors ligne et sur un autre appareil

| Scénario | Démonstration attendue |
| --- | --- |
| **C1** Persistance | Rattacher une partie visiteur, couper le réseau en montée, acheter hors connexion et rouvrir le jeu. Reconnecter, synchroniser puis reprendre sur téléphone. Comparer position, fatigue, solde et quantités au dernier pas synchronisé. Vérifier qu’aucun gain ne provient de l’absence. |
| **C2** Personnage unique | Retrouver le même aventurier sur deux appareils. Modifier gratuitement son apparence au refuge sans perdre son historique. Annuler à chacune des deux confirmations de remplacement. Après un remplacement confirmé sur un compte de test, reconnecter un appareil resté hors ligne et vérifier que l’ancienne partie ne revient pas. |
| **C3** Conflits et confidentialité | Interrompre un achat, rejouer un envoi, ouvrir deux onglets puis faire progresser deux appareils séparément. Vérifier la résolution explicite sans perte silencieuse ni doublon. Changer de compte et vérifier que le second ne peut ni consulter ni remplacer la partie du premier, y compris via une synchronisation en attente. |
| **C4** Stockage indisponible | Simuler un quota local saturé lors de l’achat. Vérifier l’absence de débit et de livraison confirmés. Après fermeture hors ligne, tester une zone disponible puis une ressource manquante. Préserver la partie lors de la mise à jour de l’application et proposer la reprise dès que la version compatible est disponible. |

### D. Optimiser son équipement

| Scénario | Démonstration attendue |
| --- | --- |
| **D1** Optimisation | Comparer deux sacs sur un même parcours, à météo, profil et intensité identiques. Vérifier le poids affiché, les fatigues et les différences d’allure. Refuser un passage sans matériel, puis le franchir avec le kit compatible. |
| **D2** Boutiques | Vérifier les mêmes essentiels et prix dans les six boutiques. Visiter un refuge et contrôler que lui seul révèle ses exclusivités. Après reprise, consulter sa fiche à distance, refuser l’achat hors site, puis acheter sur place et récupérer l’objet depuis la réserve d’un autre refuge. Vérifier qu’un achat ne réduit pas le stock des autres joueurs. |
| **D3** Achats définitifs | Annuler avant confirmation et vérifier le solde intact. Acheter, déposer puis reprendre un article dans un autre refuge sans débit ni crédit supplémentaire. Vérifier l’absence de revente et de transfert de propriété, y compris après un changement de porteur en cordée. |
| **D4** Portage | Sur un gilet de 5 L, tester 4 L, 4,1 L, 5 L puis 5,1 L. Vérifier le seuil de ballottement et le refus du dernier rangement. Tester la flasque en main face aux deux bâtons, une fixation incompatible, le retrait d’une veste à sac plein et le rappel d’une configuration après consommation. Vérifier les masses et l’absence de perte ou de duplication. |
| **D5** Création | Comparer deux avatars d’apparences différentes sur le même trajet avec météo, équipement, effort et graine identiques. Vérifier les mêmes temps, fatigues et gains, y compris avec un accessoire décoratif. Vérifier que le nom et l’apparence persistent à la reprise et sont visibles par un partenaire. |
| **D6** Apparence | Vérifier qu’un visuel 3D existe pour chaque identifiant du catalogue. Sur ordinateur et téléphone, comparer deux variantes, essayer sans acheter, équiper puis ranger un article. Vérifier le rendu en mouvement, après reprise et depuis un second joueur. |

### E. Choisir une voie selon les conditions

| Scénario | Démonstration attendue |
| --- | --- |
| **E1** Nuit | Rejoindre le premier refuge sans lampe par nuit couverte. Comparer le même passage sous la pleine lune et sous les nuages, avec et sans neige. Vérifier depuis un second joueur le faisceau puis son extinction. Tester le seuil de 20 %, une panne avant un passage technique, le changement de batterie et la reprise sans recharge. |
| **E2** Imprévus | Comparer les risques calculés sur la même descente à deux intensités, puis avec et sans pluie. Vérifier les épisodes de froid, de chaleur et d’altitude sur des scénarios contrôlés. Reprendre une décision en attente à graine identique et contrôler une seule consommation. Vérifier les anciennes courses avec « Imprévus renforcés ». |
| **E3** Conditions | À contour fixe, comparer neige et glace découverte sur les trois voies de l’Aneto. À météo identique, varier le contour pour tester une traversée supprimée et une autre qui reste obligatoire. Contrôler séparément matériel et corde, le maintien d’un obstacle rocheux, la cohérence entre deux appareils, le repli et le maintien des règles en cas de donnée manquante. |
| **E4** Même décision partout | Comparer une même traversée sur la carte, au GPS, en manuel et dans le conseil du refuge. Vérifier les motifs de refus et la dernière position valide. Tester un sommet sans voie ouverte, un sommet avec une seule variante solo et un sommet dont toutes les voies ouvertes imposent une cordée. |

### F. Explorer et préparer sa prochaine sortie

| Scénario | Démonstration attendue |
| --- | --- |
| **F1** Passeport | Contrôler chaque identifiant, zone et rareté. Comparer le relief de base et le relief fin sur les sommets, dont ceux sans altitude. Vérifier les cinq primes, le seuil exact de 3 000 m, une seule prime à l’Aneto, puis une revisite en cordée après synchronisation. |
| **F2** Carte | Au départ, vérifier les 15 sommets emblématiques visibles et aucun tampon. Repasser sur une cellule pendant la même expédition sans ajouter de visite. Refaire la trace pendant une deuxième expédition et vérifier que la fréquentation augmente sans modifier la surface explorée. Isoler une expédition, déclencher un secours et reprendre sur téléphone. Vérifier l’absence de ligne de retour, de doublon et de découverte par caméra ou fantôme. |
| **F3** Observation | Identifier un lac par chacun des quatre moyens sur des parties distinctes. Vérifier son marqueur sans tampon, puis une seule prime à la visite. Tester les trois grossissements, une crête masquant la cible, le brouillard et la caméra libre. Vérifier qu’une observation animale validée reste indépendante de la visite du lac. |
| **F4** Gardiens | Au même refuge, comparer les conseils donnés à un débutant seul et à une cordée équipée. Changer la météo et vérifier la mise à jour. Couper le réseau et vérifier les réponses locales, les données manquantes et l’absence d’appel à un service d’IA. Consulter le tableau de nuit et ignorer une proposition sans pénalité. Rétablir la connexion, publier puis retirer une annonce. Vérifier qu’une première visite guidée ne double pas la prime après reprise. |
| **F5** Exploits | Pour chaque exploit, provoquer la condition juste avant le seuil puis à égalité. Tester les interruptions de zone cardiaque, le changement de sortie, le secours et la reprise. Un déblocage par personnage. Rejouer les trois exploits sociaux avec les lots G et H. |

### G. Croiser les autres joueurs

| Scénario | Démonstration attendue |
| --- | --- |
| **G1** Monde partagé | Avec deux sessions démarrées à des heures différentes, vérifier la cohérence du soleil, de la météo et des services au même refuge, y compris après une reprise. Rejouer les transitions horaires de A3 avec les deux sessions. Vérifier visibilité, invitation, sommet commun et perte de connexion. En solo, vérifier le refus sur toutes les approches d’un sommet réservé et l’accès par une voie libre lorsqu’une seule voie est réservée. |
| **G2** Capacité | Faire entrer 10 joueurs visibles, dont les neuvième et dixième simultanément. Les faire marcher, se croiser puis se réunir au même refuge. Vérifier que chacun reçoit les neuf autres positions et peut émettre la sienne. Tester les invitations, les reconnexions et les cordées de 4, 4 et 2. Aucun participant bloqué en réception seule, aucun exploit en double. |
| **G3** Communication | Tester la roue au clavier et au toucher avec deux langues. Vérifier les destinataires à proximité et en cordée, le filtrage des identifiants inconnus et le masquage d’un joueur. Envoyer « J’ai besoin d’aide » sans déclencher de secours ni débiter de gouttes. |
| **G4** Rencontres | À moins de 30 m, tester 9 puis 10 secondes de visibilité réciproque et le masquage d’un joueur. Vérifier la tenue visible, les faisceaux de nuit et le partage volontaire d’un repère sans transmettre le profil, le contenu du sac ou la trace. |

### H. Atteindre un sommet en cordée

| Scénario | Démonstration attendue |
| --- | --- |
| **H1** Cordées | À 2, 3 et 4 joueurs, tester l’encordement, la limite de distance, le changement de premier, le portage et les dons. Refuser un cinquième membre, un baudrier manquant et un groupe sans corde. Tester le sommet réservé en guidage et hors sentier. Vérifier le tampon commun et l’absence de doublons après reprise. |
| **H2** Déconnexion | Tester une reconnexion à 179 secondes puis une expiration à 180 secondes réelles. Couper la liaison du premier et du seul porteur de corde. Vérifier la poursuite à deux en Alpinisme si le matériel le permet, le refus à deux en Expédition, le remplacement sur place, le repli sans accès au sommet et le secours à zéro goutte si le repli est impossible. Vérifier qu’une reprise tardive ne téléporte personne et ne duplique aucun objet. |
| **H3** Arrivée groupée | Sans coupure, accepter deux arrivées espacées de 60 secondes réelles et refuser à 61 secondes. Avec coupure, exiger une nouvelle validation commune. Contrôler les passages de chaque membre, y compris d’un remplaçant. Sur le sommet réservé, aucune validation individuelle en cas d’échec. Après succès, vérifier la prime unique, le bonus distinct et leur absence à la répétition. |
| **H4** Transfert interrompu | Donner la dernière ration, perdre la réponse du serveur, reconnecter un ancien appareil puis répéter la demande. Le total des deux stocks est conservé. Refaire avec la corde, le départ de son porteur puis un remplacement de personnage. Vérifier un seul propriétaire, au plus un porteur et une seule masse. |

### I. Comparer des tentatives vérifiées

| Scénario | Démonstration attendue |
| --- | --- |
| **I1** Classements | Vérifier qu’un meilleur temps hors ligne reste personnel. Comparer deux départs différents vers le même sommet, un segment en sens inverse, un passage manquant et une cordée dont un membre refuse la publication. Pour un groupe stable, vérifier que 120 secondes réelles, arrêt compris, donnent 390 secondes classées. Remplacer un membre en cours d’ascension et vérifier que le chrono collectif reste non classé. Rejouer un envoi sans doubler une ascension. Retirer un résultat et recalculer rangs et totaux publics. |
| **I2** Filtres | Pour un même joueur, enregistrer 40 min au sec et 45 min sous la pluie. Vérifier 40 min au général et 45 min avec le filtre pluie. Combiner avec la nuit et la saison, puis retirer les filtres sans modifier les chronos. Tester une météo variable et des données manquantes. Vérifier que le poids du sac reste privé par défaut. |
| **I3** Fantômes | Comparer record personnel et dernière tentative hors ligne. Tester un chrono public sans trace, puis le partage et le retrait du fantôme seul. Vérifier l’écart à un point commun, la divergence des voies et la reprise après pause. Depuis un second appareil, vérifier que le fantôme est invisible et qu’il ne permet jamais de franchir seul un passage réservé. |
| **I4** Preuve du départ | Soumettre un chrono avec une aptitude ou un équipement de départ invérifiable, puis une tentative dont un passage est manquant. Les conserver dans le carnet uniquement. Après retrait d’un partage, vérifier sur un second appareil qu’une ancienne copie ne republie ni résultat ni trace. |

### Mesures transversales

**Mesure de charge.** Pour chaque scénario, relever le délai de réception des positions au 95e percentile, le débit par joueur, les déconnexions, la fluidité sur ordinateur et téléphone et le coût par heure. Valider le lancement à 10 joueurs. Avant de relever la capacité, reprendre ces mesures par paliers jusqu’à 100 joueurs.

**Mesure du premier achat.** Sur ordinateur et téléphone, tester le trajet de référence avec le personnage initial, le GPS et l’intensité de départ à ×3,25. Chronométrer en temps réel depuis la prise de contrôle à La Besurta jusqu’à la confirmation de l’achat de la flasque, en incluant la navigation et la boutique. Relever séparément l’heure d’arrivée et le solde pour distinguer un trajet trop long, un prix trop élevé ou une difficulté à trouver l’article. Viser 5 à 10 minutes sur chaque appareil. Vérifier séparément le départ nocturne.

Avant de figer les prix, mesurer le nombre de sorties pour obtenir crampons et piolet et le gain par minute de plusieurs stratégies, dont une tenue trop chaude. Le premier refuge doit permettre au minimum l’achat de la flasque. Si une stratégie domine tous les terrains, ajuster les règles d’Aventure et conserver les résultats de référence du simulateur Course.
