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
- Realtime n’est pas utilisé ; aucune autre table, fonction ni tâche planifiée
  n’est à créer pour cette story.
