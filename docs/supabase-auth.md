# Compte Supabase (US-13) : réglages à faire à la main

Projet : `https://qhqeihwpukhviwmrvhll.supabase.co`.

Le code ne change **aucun** réglage Supabase, n’applique aucune migration et
ne touche à aucune donnée. Ce qui suit est à faire par le propriétaire du
projet, dans le tableau de bord Supabase. La seule clé présente dans le dépôt
est la clé publiable `sb_publishable_e84iAz6fItzq06JNIUw2ag_Nu2gGsxl` ; ne
jamais ajouter de clé `service_role`, de clé secrète ni l’ancienne clé « anon »
au format JWT.

## 1. Authentication → URL Configuration

- **Site URL** : `https://pyrenees-3d.vercel.app`
- **Redirect URLs** (une par ligne) :
  - `https://pyrenees-3d.vercel.app`
  - `https://pyrenees-3d.vercel.app/**`
  - `http://localhost:8080/**` (`trunk serve`)
  - `http://127.0.0.1:8080/**`
  - si le tableau de bord accepte le joker de port : `http://localhost:*` et
    `http://127.0.0.1:*`

L’application envoie `emailRedirectTo = <origine de la page>/` (par exemple
`https://pyrenees-3d.vercel.app/` ou `http://localhost:8080/`). Une adresse
absente de cette liste fait revenir le lien sur la Site URL.

## 2. Authentication → Sign In / Providers → Email

- **Email** : activé (connexion par lien magique / OTP).
- **Allow new users to sign up** : **désactivé**. L’application demande le
  lien avec `shouldCreateUser: false` : aucun compte n’est créé à la volée, et
  l’écran « Vérifiez vos e-mails » est le même qu’une adresse ait un compte ou
  non.

## 3. Authentication → Users : créer l’utilisateur

Les inscriptions étant fermées, le compte doit exister avant la première
connexion : **Add user → Create new user**, avec l’adresse du propriétaire,
cocher **Auto Confirm User** (e-mail confirmé). Le mot de passe demandé par le
formulaire n’est jamais utilisé par l’application (connexion par lien
uniquement).

## 4. Authentication → Email Templates → Magic Link

L’application lit au retour `?token_hash=…&type=…` dans l’adresse
(`read_link_return`, `crates/pyren3d-terrain/src/account.rs` : `type` doit
valoir `email`, `magiclink` ou `signup`) et appelle `verifyOtp`, puis retire
ces paramètres de la barre d’adresse. Modèle conseillé :

```html
<h2>Votre lien de connexion Pyrénées 3D</h2>
<p><a href="{{ .RedirectTo }}?token_hash={{ .TokenHash }}&type=email">Se connecter</a></p>
<p>Ce lien est valable 1 heure et ne sert qu’une fois. Si vous n’êtes pas à l’origine de cette demande, ignorez ce message.</p>
```

`{{ .RedirectTo }}` est l’`emailRedirectTo` envoyé par la page (déjà terminé
par `/`). Un lien laissé au modèle par défaut (fragment
`#access_token=…&refresh_token=…`) est aussi accepté (`setSession`), mais le
modèle ci-dessus résiste mieux aux scanners de messagerie qui ouvrent les
liens : rien n’est consommé tant que la page n’a pas appelé `verifyOtp`.

## 5. SMTP intégré : limites

Le SMTP fourni par Supabase n’envoie qu’environ **2 e-mails par heure**, et
**uniquement aux adresses membres de l’organisation Supabase**. L’adresse du
propriétaire doit donc être membre de l’organisation. Au-delà (autre adresse,
plus d’envois), configurer un SMTP personnalisé (Authentication → Emails →
SMTP Settings, par exemple Resend). L’application affiche « Trop de liens
demandés. Réessayez dans une heure. » quand le quota est atteint.

## 6. Migration à appliquer : heures des points des traces

Fichier : `supabase/migrations/20261201020000_track_point_times.sql`, à
exécuter dans **SQL Editor** (ou `supabase db push`), après les deux
migrations déjà appliquées. Elle ajoute seulement la colonne nullable
`public.tracks.point_times jsonb` (heure de chaque point, tableau parallèle à
`geometry.coordinates`, secondes depuis le 1er janvier 1970 UTC, `null` pour un
point sans `<time>`, colonne entière `null` pour une trace sans heures).
Aucune donnée ni politique n’est modifiée ; elle peut être rejouée.

**Le client tolère son absence** : si PostgREST refuse l’envoi d’une trace
avec l’erreur `PGRST204` sur `point_times`, l’application renvoie la même
ligne sans ce champ (et l’omet pour le reste de la session). La
synchronisation fonctionne donc avant comme après la migration ; les heures
des points ne sont simplement pas conservées côté serveur tant qu’elle n’est
pas appliquée (elles restent dans la copie IndexedDB).

## 7. Ce qui reste tel quel

- La migration `20261201000000_tracks.sql` et ses politiques RLS
  (`owner = auth.uid()` pour le rôle `authenticated`) restent inchangées :
  les traces restent privées.
- Les photos sont un album de famille. `20261201010000_photos.sql` crée la
  table et le bucket ; `20261204162000_photos_public_read.sql` ouvre la
  lecture : `SELECT` pour `anon` et `authenticated` sur `public.photos` et
  `storage.objects`, bucket `photos` public. Les écritures (upload, mise à
  jour, suppression) restent limitées au propriétaire connecté, dans le
  dossier `<uid>/…`. L’application charge l’album au démarrage, même sans
  session, via le client supabase-js et la clé publishable (téléchargement
  Storage ou URL publique `/storage/v1/object/public/photos/…`).
- Aucune autre table, fonction ni tâche planifiée n’est à créer pour cette
  story. Realtime n’est utilisé que par le multijoueur (US-24, section 8).

## 8. Multijoueur (US-24) : Realtime, canal privé `monde-maladeta`

Le multijoueur n’écrit rien en base : un seul canal Realtime privé,
`monde-maladeta`. Presence porte la connexion et le prénom des comptes
(`{ v: 1, prenom, t0 }`, clé = `sub` du JWT) ; Broadcast, événement `p`, porte
les positions (paquet compact, sans nom, sans couleur, sans hauteur). Le client
réutilise le client supabase-js de `auth.js` : le socket porte le JWT de la
session (rôle `authenticated`), ou, pour un visiteur, la **clé publishable,
qui correspond au rôle `anon`**.

Prénom affiché pour un compte : `user_metadata.first_name` (ou `prenom`,
`given_name`), sinon le premier mot de `name` / `full_name`, sinon la première
partie de l’adresse e-mail avant `@` (coupée à `.`, `_`, `-`, `+` ou un
chiffre), avec une majuscule : `antoine.moreaux@…` donne « Antoine ».
Renseigner `first_name` dans les métadonnées de l’utilisateur (Authentication →
Users) pour un autre prénom. Un visiteur s’affiche toujours « Visiteur ».

À faire une fois, par le propriétaire :

1. **Appliquer la migration**
   `supabase/migrations/20261205100000_realtime_multiplayer.sql`, dans
   **SQL Editor** (coller le fichier, Run) ou avec `supabase db push`. Elle ne
   crée que quatre politiques RLS sur `realtime.messages`, limitées au sujet
   `monde-maladeta` (`realtime.topic()`) :
   - `authenticated` : recevoir (`select`) et émettre (`insert`) Broadcast et
     Presence ;
   - `anon` : recevoir Broadcast et Presence, émettre **Broadcast seulement**
     (un visiteur ne peut pas écrire dans Presence, donc pas de prénom).

   RLS est déjà active sur `realtime.messages` : la migration ne l’active pas
   (cette commande échouerait, `42501 must be owner`). Elle peut être rejouée
   (`drop policy if exists` avant chaque `create policy`).
2. **Realtime → Settings : désactiver « Allow public access »**, pour que seuls
   les canaux privés soient acceptés et que les politiques ci-dessus
   s’appliquent à tout le monde.

Les politiques sont évaluées **à la connexion au canal et au renouvellement du
JWT**, pas à chaque message : après un changement de politique, recharger les
onglets ouverts. Tant que la migration n’est pas appliquée (ou si l’accès
public reste activé avec un canal privé refusé), le panneau « En ligne »
affiche « Canal indisponible » et le reste de l’application fonctionne.

Plan Free (décision PO) : le client régule lui-même son débit
(`f × n × (n + 1) ≤ 80` événements/s, 5 Hz jusqu’à 3 joueurs, 1 Hz à 7 et 8,
8 émetteurs au plus, repli d’un cran pendant 60 s après une déconnexion
`tenant_events`). Les positions ne partent que pendant le
mouvement : après 1 s d’immobilité, une dernière position, puis plus rien
(aucun battement de position). Un compte immobile reste présent par un
battement Presence (`track` du même `{ v: 1, prenom, t0 }`) toutes les 20 s,
2 au plus par 30 s ; un visiteur, qui ne peut pas écrire dans Presence, envoie
un petit paquet de présence sans position toutes les 20 s, et n’est affiché
« Signal perdu » qu’après 45 s sans aucun paquet (retiré à 60 s). Suivre le quota mensuel (2 millions de messages) dans
Usage.

**Développement uniquement** : `?mp=local` dans l’adresse remplace Supabase
par un `BroadcastChannel` entre les onglets du même navigateur (Presence et
Broadcast émulés ; `&mp_as=Julien` simule un compte, sinon un visiteur). Ce
mode n’est jamais actif sans ce paramètre et ne contacte pas Supabase.

## 9. Profil coureur (US-25) : table `profil_physio`, consentement santé

Le profil physiologique (masse, VO2max, FC max, FC de repos, âge, seuil,
glucides) sert au sous-mode Trail **Réaliste** et, plus tard, aux temps
estimés. La FC et le VO2max peuvent être des **données de santé** (RGPD,
art. 9) : rien n’est envoyé sans consentement explicite.

- **Visiteur** : profil gardé dans ce navigateur (`localStorage`, clé
  `pyren3d.profil.v1`), jamais envoyé.
- **Compte sans consentement** : même chose, aucun appel réseau avec le
  profil. Le pied du formulaire « Mon profil » montre le texte de
  consentement et une case **non cochée** « J’accepte d’enregistrer ces
  données de santé dans mon compte ».
- **Compte avec consentement** : une ligne dans `public.profil_physio`
  (`consent_at` = date de l’accord). À la connexion, si le compte a déjà une
  ligne, elle est utilisée (la copie locale reste sur l’appareil) ; sinon, si
  un profil local existe, l’application propose de l’enregistrer dans le
  compte — cette proposition est la demande de consentement (« Plus tard » :
  plus reproposé sur cet appareil).
- **Retrait** (« Retirer mon accord », puis confirmation) : la ligne est
  **supprimée** ; une copie reste dans ce navigateur.
- Rien de ce profil ne passe par Realtime (US-24).

À faire une fois, par le propriétaire : **appliquer la migration**
`supabase/migrations/20261205110000_profil_physio.sql`, dans **SQL Editor**
(coller le fichier, Run) ou avec `supabase db push`. Elle crée :

- la table `public.profil_physio`, une ligne par utilisateur
  (`user_id uuid primary key default auth.uid()`, supprimée avec le compte),
  les champs du profil avec des contraintes de plages plausibles (les mêmes
  que le formulaire), les drapeaux `vo2max_estimated` / `hr_max_estimated`,
  `source` (`manuel` ou `coros`, pour l’import Coros US-12b), `consent_at`
  **obligatoire** (une ligne n’existe qu’avec consentement), `params_version`
  (version de `modele-physio.v1.json`), `created_at`, `updated_at` (tenu à
  jour par un déclencheur) ;
- RLS activée, quatre politiques propriétaire pour `authenticated`
  (`select`, `insert`, `update`, `delete`, `(select auth.uid()) = user_id`).
  Rien pour `anon`.

Elle peut être rejouée (`create table if not exists`, `drop policy if
exists` avant chaque `create policy`). Tant qu’elle n’est pas appliquée,
l’enregistrement dans le compte échoue avec un message dans le formulaire ;
le profil local reste utilisable.

**Développement uniquement** : `?profil=dev-compte` dans l’adresse émule un
compte connecté (identifiant `dev-compte`) dont la « ligne serveur » vit en
mémoire dans l’onglet (`profil.js`), pour capturer le parcours de
consentement sans vraie connexion. Jamais actif sans ce paramètre ; ne
contacte pas Supabase.
