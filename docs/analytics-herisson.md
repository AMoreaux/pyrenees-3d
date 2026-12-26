# Analytics d’Hérisson

Le créateur veut savoir si les nouveaux joueurs entrent dans le massif, où leur progression s’arrête et s’ils reviennent. La production propose de participer aux statistiques sur l’accueil. **Seuls les joueurs qui acceptent sur cet appareil sont mesurés.** Les taux décrivent cette population à partir de son acceptation. La publication des réalisations collectives en Aventure reste indépendante. Une migration seule ne démarre aucun envoi.

## Lot 1 · Tableau de bord privé

Après connexion, ouvrir `/admin/analytics` sur Vercel ou le serveur de jeu, ou directement `/?admin=analytics` avec Trunk. La page utilise la session du jeu, sans charger le moteur 3D. Seul l’UUID du créateur configuré dans PostgreSQL peut obtenir les chiffres. Le pseudo, les métadonnées éditables et les droits en compétition ne donnent aucun accès.

Après connexion avec COROS ou Strava, rouvrir le lien si le retour du service conduit à l’accueil. En cas de refus initial, la page indique une référence personnelle de 12 caractères, le début de l’UUID du compte connecté sans tirets. Elle permet au propriétaire du projet de retrouver le bon compte quand le fournisseur ne transmet pas de courriel. Vérifier le fournisseur et la correspondance unique avant de configurer l’UUID complet. La référence ne permet pas de se connecter.

Le bouton **Actualiser** recharge tous les indicateurs ensemble. Les périodes couvrent aujourd’hui, les 7 ou les 30 derniers jours calendaires, jour courant compris. Toutes les dates sont en UTC. Sur le graphique, déplacer le curseur au doigt, à la souris ou avec les flèches pour lire chaque journée.

La liste **En ligne** montre au créateur les pseudos de dossard des comptes actifs durant les 90 dernières secondes. Une vérification toutes les 30 secondes tant que la page est visible, puis au retour dans l’onglet, met à jour la liste sans changer le jour ou la période sélectionnés. Une erreur masque les pseudos et un refus d’accès efface aussi les autres statistiques. Un compte connecté sur plusieurs appareils apparaît une seule fois.

La présence est estimée à partir des lots reçus. Une arrivée peut attendre le prochain envoi puis le prochain rafraîchissement. Un compte peut rester visible quelque temps après son départ ou disparaître pendant une expédition Cloudflare. Les visiteurs, le créateur et les comptes de test exclus ne sont pas comptés.

| Indicateur | Calcul et interprétation |
| --- | --- |
| Joueurs actifs | Nombre de comptes distincts ayant transmis au moins un lot sur la période. Un même compte sur deux appareils compte une fois. |
| En ligne | Dernière activité reçue depuis moins de 90 secondes. Une interruption réseau ou une expédition différée peut faire sortir un joueur du décompte. |
| Nouveaux joueurs | Première observation depuis le début de la mesure. À l’activation, un ancien joueur de retour entre aussi dans cette cohorte. |
| Temps actif | Secondes réelles où l’onglet est visible, jusqu’à 60 secondes après une entrée, une interaction, une navigation ou une progression à pied en Aventure. La vitesse simulée ne multiplie pas cette durée. Une longue lecture sans interaction peut être sous-estimée. |
| Par joueur actif | Temps actif total divisé par les comptes distincts de la période. |
| Temps par mode | Durée selon l’écran affiché, préparation comprise. Trail inclut l’exploration et le bilan, Compétition le direct et Parenthèses la lecture des récits. Le solde couvre les menus, la fiche, le choix d’un récit et les exercices d’escalade, d’alpinisme et de parapente ouverts depuis l’accueil. Les exercices lancés chez le gardien restent comptés dans Aventure. |
| Aventure | Somme des mètres parcourus, du dénivelé positif et des arrivées aux sommets dans le jeu. Aucun import de sortie sportive. |
| Chargement 3D | Réussite au premier signal `pyren3d-world-ready`, durée moyenne depuis la demande du monde, ou erreur si l’écran fatal apparaît avant. Les chargements interrompus sans signal restent inconnus. |
| Reprise sur un autre appareil | Nombre d’alertes **Derniers pas non confirmés** divisé par le nombre de demandes **Reprendre ici** ayant reçu une réponse ou atteint le délai d’attente. Le tableau affiche les deux totaux de la période et leur rapport. Un tiret indique qu’aucune demande n’a été observée. |

### Fréquence des alertes de reprise

Seul l’appareil qui demande la [reprise](aventure-marche.md#passer-du-téléphone-à-lordinateur) compte le résultat, y compris si le joueur annule après avoir vu l’alerte. Annuler avant de demander la reprise ne compte pas. Une nouvelle tentative compte à nouveau. Les synchronisations automatiques et les ouvertures après libération ou expiration de la session restent hors du calcul. On ne peut donc pas déduire la fréquence sur l’ensemble des changements d’appareil.

La [migration de suivi](../supabase/migrations/20261226135656_analytics_handoffs.sql) doit précéder la mise en ligne du client. Elle complète les cumuls quotidiens privés avec deux entiers, `handoffs` et `handoff_alerts`. Le collecteur les joint au même lot, dans la limite de 100 demandes par lot, sans identifiant d’appareil ni données de sauvegarde. Les anciens clients restent compatibles. Pendant une expédition Cloudflare, les mesures attendent le retour à l’accueil. Les fermetures brutales peuvent donc fausser le taux.

### Entonnoir et retours

Les deux sections historiques sont indépendantes du sélecteur. L’entonnoir compte les joueurs à cinq étapes dans l’ordre, depuis le début du suivi. Après la première ouverture observée viennent le chargement de la 3D, le premier mètre en Aventure, le premier succès permanent et le premier sommet. Aucun achat n’est requis. La base conserve seulement le rang maximal atteint. Un même envoi peut valider plusieurs étapes. Un sommet signalé avant le premier succès dans un envoi précédent compte dans les ascensions, mais il faut atteindre un sommet après ce succès pour terminer le parcours.

La largeur en haut de chaque bande représente la part des joueurs ayant atteint l’étape parmi les comptes ayant ouvert le jeu. Le pourcentage global rapporte les joueurs arrivés au sommet aux ouvertures uniques. Chaque baisse est calculée par rapport à l’étape précédente. La plus forte baisse en proportion apparaît en rouge. Un tiret indique qu’il n’y a pas de base de comparaison. Un joueur absent d’une étape peut encore progresser ou avoir choisi un autre mode.

Pour J+1, J+7 et J+30, le dénominateur comprend tous les comptes dont le jour cible est entièrement écoulé. Le numérateur compte les joueurs actifs ce jour précis. Par exemple, pour une première visite le 2 mai, une activité le 9 mai valide J+7, visible à partir du 10 mai à 0 h UTC. Un tiret indique un dénominateur nul.

## Lot 2 · La vie du massif

Le [bloc public](../crates/pyren3d-viewer/massif.js) apparaît à la connexion et sous les disciplines de l’accueil. Les totaux portent sur les contributions Aventure reçues depuis l’activation. Les distances et le D+ sont des différences positives entre deux relevés de la même sortie, même quand l’enregistrement de la trace est suspendu. La première lecture d’une sauvegarde établit une référence. Les arrivées viennent du registre des visites du moteur. Rester au sommet ou recevoir une confirmation de cordée tardive ne produit pas une deuxième ascension. Revenir après avoir quitté la zone peut en produire une, même si la récompense du jour est épuisée. Chaque membre d’une cordée compte pour sa propre arrivée.

Le public voit seulement les kilomètres, le D+, les ascensions et celles de l’Aneto. Les identifiants des sommets servent à valider les arrivées et à compter celles de l’Aneto (`4252339778`). Les statistiques ne conservent aucun classement par sommet.

Il faut cinq comptes contributeurs pour afficher les totaux. Une erreur de lecture masque le bloc sans interrompre le jeu. Ce seuil ne garantit pas à lui seul l’anonymat, en particulier par comparaison de relevés successifs.

## Collecte et protection des données

- Le [démarrage](../crates/pyren3d-viewer/startup.js) attend un compte vérifié par [Supabase](supabase-auth.md). Le [collecteur](../crates/pyren3d-viewer/analytics.js) vérifie ensuite son éligibilité. Visiteur, dossard délégué, reprise locale hors ligne et page créateur n’émettent aucun lot. Le créateur et les comptes de test sont exclus à l’écriture et à la lecture, même si l’exclusion est ajoutée plus tard.
- La [migration initiale](../supabase/migrations/20261226090000_analytics.sql) isole les tables dans un schéma privé. La [migration de collecte](../supabase/migrations/20261226100427_analytics_collection.sql) permet de recueillir les mesures avant la désignation du créateur. Dans cet état personne ne peut consulter le tableau ni publier de totaux. Dès l’attribution des droits, les contributions antérieures du créateur sont exclues des calculs. Les fonctions publiques exécutent des requêtes fixes avec un chemin de recherche vide. Chaque écriture compare l’UUID d’origine à `auth.uid()`, vérifie l’identité et les exclusions et refuse les champs inconnus. La seule fonction accessible au rôle anonyme est `analytics_massif()`. Les réponses ne contiennent ni UUID ni parcours individuel.
- Le choix **Accepter** ou **Refuser** est mémorisé par compte et par navigateur dans `pyren3d.analytics.v1.<uuid>`. Sans stockage disponible, le choix vaut pour la page courante. Sur l’accueil, rouvrir **Statistiques de jeu** sous les disciplines pour modifier le choix. Refuser arrête les prochains envois sans supprimer les mesures déjà reçues. Aucun nom, courriel, contenu de formulaire, mesure physiologique, position, trace GPS, URL ou texte d’erreur dans les lots. Les compteurs liés à l’UUID en base restent des données personnelles. Le fournisseur d’hébergement peut en outre avoir ses propres journaux techniques.
- Le tableau de bord (`analytics_dashboard`) et la liste (`analytics_online`) vérifient l’UUID du créateur en base avant de lire les pseudos de dossard dans Supabase Auth. Aucun historique de pseudos ni copie dans les tables de mesure. Un pseudo absent, trop long, contenant un signe @, un chevron ou un caractère de contrôle est remplacé par « Joueur sans pseudo ». Un pseudo peut identifier une personne. Informer les joueurs de cette visibilité auprès du créateur avant la mise en service.
- Un envoi groupé toutes les 30 secondes, avec tentative au masquage de l’onglet ou au départ. Le dernier envoi est incertain si le navigateur s’arrête. Après une coupure, le même identifiant de lot est réutilisé et son retard est indiqué pour préserver le temps du lot suivant. PostgreSQL sérialise par joueur, déduplique et plafonne la durée créditée entre deux observations pour limiter les chevauchements. Les journées sont celles de la réception. Ces statistiques déclaratives ne constituent pas une preuve de performance.
- Pendant une [expédition Cloudflare](aventure-relais.md), le jeu suspend Supabase. Si le joueur était déjà suivi, les compteurs restent en mémoire et partent à la fermeture normale de l’expédition. Une fermeture brutale, un rechargement ou une reprise directe avec le seul jeton du Worker peuvent perdre ces mesures. Le cumul d’un lot est borné à 4 h, 300 km, 50 000 m D+ et 100 sommets. La durée d’un chargement est bornée à 10 minutes.
- La base garde par compte la première date, le dernier passage, le rang atteint, les retours à J+1, J+7 et J+30 et les totaux de la communauté. Chaque nouvelle écriture purge les reçus antérieurs à hier et les cumuls quotidiens au-delà de trente jours. Elle accepte au maximum 4 000 lots par compte et par jour. La suppression du compte supprime ses contributions par cascade. Les autres cumuls sont conservés sans échéance automatique dans cette version. Fixer la durée et organiser la purge avant activation.

## Mise en service sur un environnement autorisé

1. Vérifier l’information des joueurs, la base légale, les modalités du choix, la durée de conservation et le seuil de publication.
2. Appliquer les migrations dans l’ordre sur une **base de test**. Dans l’éditeur SQL administrateur, créer la configuration puis renseigner l’UUID Auth du créateur une fois le compte vérifié et chaque UUID à exclure. Les valeurs entre chevrons sont à remplacer. Ne jamais intégrer de clé secrète dans le client.

```sql
insert into herisson_analytics.settings default values on conflict do nothing;
-- Une fois le compte identifié
update herisson_analytics.settings set creator = '<uuid-créateur>' where creator is null;
insert into herisson_analytics.excluded (player) values ('<uuid-test>');
```

3. Construire le site de test avec `HERISSON_ANALYTICS=1` et `trunk build --release` dans `crates/pyren3d-viewer`. Sans variable, la [CI](../.github/workflows/ci.yml) active la proposition uniquement pour la livraison de `main` sur le dépôt de production. Une variable GitHub Actions `HERISSON_ANALYTICS=0` coupe la proposition au prochain déploiement. PostgreSQL contrôle l’accès indépendamment de la compilation.
4. Activer séparément l’écriture, puis l’affichage public après recette et désignation du créateur. L’arrêt immédiat des deux se fait en repassant les deux valeurs à `false`. La lecture privée reste disponible au créateur.

```sql
update herisson_analytics.settings set enabled = true;
-- Après contrôle des agrégats
update herisson_analytics.settings set publish = true;
-- Pour arrêter
update herisson_analytics.settings set enabled = false, publish = false;
```

## Recette

Depuis la racine, lancer `node --test crates/pyren3d-viewer/*.test.mjs`. Le [banc PostgreSQL temporaire](../scripts/test-adventure-party.sh) exécute les [assertions SQL](../scripts/test-analytics.sql) après la création du catalogue. Voir les [prérequis du banc](aventure-reseau.md).

- Tester hors connexion, en visiteur, avec le créateur, un compte exclu et un membre ordinaire. Vérifier les droits avec les rôles SQL et contrôler les requêtes réseau. La page privée doit refuser le membre et effacer ses chiffres après perte de droits.
- Sur ordinateur et téléphone, changer de période, parcourir les trente jours, tester un tableau vide, puis une panne réseau. Les valeurs absentes ne doivent pas apparaître comme des taux observés de 0 %.
- Masquer l’onglet, changer d’appareil, rejouer un lot, reprendre une sauvegarde et simuler une réponse perdue. Contrôler les totaux et le plafond du temps actif.
- Lancer `node scripts/test-adventure-session.mjs` pour vérifier une reprise confirmée dans chaque sens, une annulation avant la demande et une annulation après l’alerte. Dans le tableau, contrôler le nombre de demandes, les alertes et le taux sur chaque période.
- Sur un jeu de données synthétique, franchir le seuil public, retirer un contributeur et vérifier les jours frontières de chaque cohorte. Vérifier la disparition d’un pseudo après 90 secondes sans activité et le rafraîchissement au retour sur la page.
