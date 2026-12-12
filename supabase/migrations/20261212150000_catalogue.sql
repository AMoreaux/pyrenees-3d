-- US-38 « Catalogue d'équipements et de ravitaillement (vraies marques) ».
--
-- The catalogue itself is a static file served with the app
-- (`crates/pyren3d-viewer/donnees/catalogue-equipements.v1.json`): never in
-- Supabase (D38-1). « Récents » stay in the browser's `localStorage`
-- (D38-8): never in Supabase.
--
-- What the Sac stores changes only by optional keys inside its existing
-- JSON columns: every line copied from the catalogue carries `origine`
-- (`catalogue`; absent = `personnalise`), `reference` `{id, revision,
-- statut}` and `modifie`; a container `filtre`, a layer `coupe_vent`, a
-- gear row `nom` and `usages` `{neve, glacier, pente_raide}`. The
-- `articles`, `contenants`, `vetements` and `au_refuge` checks only bound
-- the type, the count and the size, which those keys fit in.
--
-- The one bound to widen: `public.sac.materiel` was limited to 1 KiB for
-- three `{emporte, masse_kg}` rows; three catalogue copies (name, usages,
-- reference) can exceed it in `jsonb`. The check is recreated at 4 KiB,
-- same keys (`crampons`, `piolet`, `batons` only), same nullability.
--
-- No data change. The owner-only RLS policies of `public.sac` (`sac_*_own`)
-- are unchanged; nothing is granted to `anon`. Nothing of this is ever
-- broadcast by the multiplayer (US-24).
--
-- Strictly additive and idempotent: the constraint dropped if it exists,
-- then added again; comments replaced.

alter table public.sac drop constraint if exists sac_materiel_check;
alter table public.sac add constraint sac_materiel_check check (
  materiel is null or (
    jsonb_typeof(materiel) = 'object'
    and pg_column_size(materiel) <= 4096
    and (materiel - 'crampons' - 'piolet' - 'batons') = '{}'::jsonb
  )
);

comment on column public.sac.materiel is
  'US-34: JSON object {crampons, piolet, batons}, each {emporte (boolean), masse_kg (0.01-3)}; US-38 copies add nom, usages {neve, glacier, pente_raide}, origine, reference {id, revision, statut}, modifie; null = nothing carried.';

comment on column public.sac.articles is
  'JSON array (<= 30) of {nom, glucides_g_par_portion, kind: glucose | glucose_fructose, masse_g_par_portion, quantite (1-99)}; US-38 copies add origine, reference {id, revision, statut}, modifie.';

comment on column public.sac.contenants is
  'US-29: JSON array (<= 10) of {nom, contenance_l (0.1-3.0), quantite (1-9), masse_vide_g (0-1000 or null), plein_au_depart}; US-38 adds filtre and, for copies, origine, reference {id, revision, statut}, modifie.';

comment on column public.sac.vetements is
  'US-31: JSON array (<= 12) of {nom, type, masse_g (1-3000), impermeable, clo (0-3 or null = default of the type), portee_au_depart}; US-38 adds coupe_vent and, for copies, origine, reference {id, revision, statut}, modifie; null = no layer.';
