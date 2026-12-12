// Verificateur du catalogue d'équipements US-38.
// Miroir manuel du schéma catalogue-equipements.v1.schema.json : Node pur, sans dépendance ni réseau.
//
// Import :
//   import { verify } from "./tools/catalogue-verifier.mjs";
//   const erreurs = verify(catalogueObj, idsList); // [] si valide
//
// CLI :
//   node tools/catalogue-verifier.mjs [chemin-du-catalogue]
//
// Le fichier d'ids (catalogue-equipements.ids.txt) est cherché à côté du catalogue.

const DATE = /^\d{4}-\d{2}-\d{2}$/;
const ID = /^[a-z0-9]+(-[a-z0-9]+)*$/;

const CATEGORIES = ["alimentation", "hydratation", "vetement", "alpinisme"];
const STATUTS = ["a_verifier", "verifie"];
const SOURCES = ["fiche_fabricant", "emballage", "pesee_personnelle", "norme", "hypothese_designer"];
const FORMES = ["gel", "puree", "barre", "boisson", "solide"];
const TYPES_GLUCIDES = ["glucose_seul", "glucose_fructose", "non_precise"];
const TYPES_HYDRATATION = ["flasque", "poche", "bouteille", "flasque_filtrante", "filtre"];
const TYPES_ISO9920 = [
  "maillot_court", "maillot_long", "short", "collant", "pantalon",
  "polaire", "veste", "veste_isolante", "autre",
];
const COUCHES = ["base", "intermediaire", "isolante", "externe"];
const TYPES_ALPINISME = ["crampons", "piolet", "batons"];
const USAGES = ["neve", "glacier", "pente_raide"];

function estNombre(v) {
  return typeof v === "number" && Number.isFinite(v);
}
function estTexte(v) {
  return typeof v === "string";
}
function positif(v) {
  return estNombre(v) && v > 0;
}

// Vérifie un bloc de catégorie ; renvoie la liste des erreurs avec le préfixe donné.
function verifierBloc(article, prefixe, errs) {
  const bloc = article[article.categorie];
  if (bloc === undefined || bloc === null || typeof bloc !== "object" || Array.isArray(bloc)) {
    errs.push(`${prefixe} : bloc « ${article.categorie} » manquant`);
    return;
  }
  const p = `${prefixe}.${article.categorie}`;
  const req = (champ, ok, desc) => {
    if (!ok) errs.push(`${p}.${champ} : ${desc} attendu`);
  };

  if (article.categorie === "alimentation") {
    req("forme", FORMES.includes(bloc.forme), "forme (gel, puree, barre, boisson ou solide)");
    req("glucides_g", estNombre(bloc.glucides_g) && bloc.glucides_g >= 0, "nombre ≥ 0");
    req("type_glucides", TYPES_GLUCIDES.includes(bloc.type_glucides), "type_glucides (glucose_seul, glucose_fructose ou non_precise)");
    if (bloc.ratio_glucose_fructose !== undefined) {
      const r = bloc.ratio_glucose_fructose;
      req("ratio_glucose_fructose", typeof r === "object" && r !== null && !Array.isArray(r)
        && positif(r.glucose) && positif(r.fructose)
        && Object.keys(r).every((k) => k === "glucose" || k === "fructose"),
      "{ glucose, fructose } positifs");
    }
    if (bloc.dilution_ml !== undefined) req("dilution_ml", positif(bloc.dilution_ml), "nombre > 0");
    if (bloc.sodium_mg !== undefined) req("sodium_mg", estNombre(bloc.sodium_mg) && bloc.sodium_mg >= 0, "nombre ≥ 0");
    if (bloc.cafeine_mg !== undefined) req("cafeine_mg", estNombre(bloc.cafeine_mg) && bloc.cafeine_mg >= 0, "nombre ≥ 0");
  } else if (article.categorie === "hydratation") {
    req("type", TYPES_HYDRATATION.includes(bloc.type), "type (flasque, poche, bouteille, flasque_filtrante ou filtre)");
    req("volume_ml", positif(bloc.volume_ml), "nombre > 0");
    if (bloc.filtration !== undefined) {
      const f = bloc.filtration;
      const liste = (v) => Array.isArray(v) && v.every(estTexte);
      req("filtration.retient", f !== null && typeof f === "object" && !Array.isArray(f) && liste(f.retient), "liste de textes");
      if (f !== null && typeof f === "object" && !Array.isArray(f)) {
        req("filtration.ne_traite_pas", liste(f.ne_traite_pas), "liste de textes");
      }
    }
  } else if (article.categorie === "vetement") {
    req("couche", COUCHES.includes(bloc.couche), "couche (base, intermediaire, isolante ou externe)");
    req("zone", estTexte(bloc.zone) && bloc.zone.length > 0, "texte");
    req("type_iso9920", TYPES_ISO9920.includes(bloc.type_iso9920), "type ISO 9920 de l'appli");
    req("clo", bloc.clo === null || (positif(bloc.clo)), "null ou nombre > 0");
    if (typeof bloc.clo === "number") {
      req("clo_origine", estTexte(bloc.clo_origine) && bloc.clo_origine.length > 0, "clo chiffré : clo_origine exigé");
    }
    req("impermeable", typeof bloc.impermeable === "boolean", "booléen");
    req("coupe_vent", typeof bloc.coupe_vent === "boolean", "booléen");
  } else {
    req("type", TYPES_ALPINISME.includes(bloc.type), "type (crampons, piolet ou batons)");
    req("usages", Array.isArray(bloc.usages) && bloc.usages.length > 0
      && bloc.usages.every((u) => USAGES.includes(u))
      && new Set(bloc.usages).size === bloc.usages.length,
    "liste non vide de usages ⊂ neve, glacier, pente_raide");
    if (bloc.materiau !== undefined) req("materiau", estTexte(bloc.materiau) && bloc.materiau.length > 0, "texte");
    if (bloc.longueur_cm !== undefined) req("longueur_cm", positif(bloc.longueur_cm), "nombre > 0");
    if (bloc.fixation !== undefined) req("fixation", estTexte(bloc.fixation) && bloc.fixation.length > 0, "texte");
  }

  // Champs inconnus dans le bloc (hors champs libres x_… au niveau de l'article).
  for (const k of Object.keys(bloc)) {
    if (!k.startsWith("x_")) {
      const connus = {
        alimentation: ["forme", "glucides_g", "type_glucides", "ratio_glucose_fructose", "dilution_ml", "sodium_mg", "cafeine_mg"],
        hydratation: ["type", "volume_ml", "filtration"],
        vetement: ["couche", "zone", "type_iso9920", "clo", "clo_origine", "impermeable", "coupe_vent"],
        alpinisme: ["type", "usages", "materiau", "longueur_cm", "fixation"],
      }[article.categorie];
      if (!connus.includes(k)) errs.push(`${p}.${k} : champ inconnu (les champs libres x_… vivent au niveau de l'article)`);
    }
  }
}

// Vérifie le catalogue complet contre la liste d'ids publiés.
// catalogue : objet décodé du JSON ; idsList : tableau des ids du registre.
// Renvoie un tableau de messages d'erreur (vide si le catalogue est valide).
export function verify(catalogue, idsList) {
  const errs = [];
  if (catalogue === null || typeof catalogue !== "object" || Array.isArray(catalogue)) {
    return ["racine : objet attendu"];
  }

  if (catalogue.version_schema !== 1) errs.push("version_schema : la constante 1 est attendue");
  if (!estTexte(catalogue.revision) || !DATE.test(catalogue.revision)) {
    errs.push("revision : date AAAA-MM-JJ attendue");
  }
  if (!estTexte(catalogue.avertissement) || catalogue.avertissement.length === 0) {
    errs.push("avertissement : texte attendu");
  }
  if (!Array.isArray(catalogue.articles)) {
    errs.push("articles : liste attendue");
    return errs;
  }

  const idsRegistre = new Set(Array.isArray(idsList) ? idsList : []);
  const vus = new Map();
  catalogue.articles.forEach((a, i) => {
    const prefixe = `articles[${i}]`;

    if (a === null || typeof a !== "object" || Array.isArray(a)) {
      errs.push(`${prefixe} : objet attendu`);
      return;
    }
    for (const champ of ["id", "categorie", "marque", "produit", "masse_g", "verification"]) {
      if (!(champ in a)) errs.push(`${prefixe} : champ obligatoire « ${champ} » manquant`);
    }
    if (errorsEarly(errs, prefixe, a)) return;

    if (!estTexte(a.id) || !ID.test(a.id)) errs.push(`${prefixe}.id : minuscules ASCII et tirets attendus (${ID})`);
    if (vus.has(a.id)) errs.push(`${prefixe}.id « ${a.id} » : déjà présent (articles[${vus.get(a.id)}])`);
    else vus.set(a.id, i);

    if (!CATEGORIES.includes(a.categorie)) {
      errs.push(`${prefixe}.categorie : alimentation, hydratation, vetement ou alpinisme attendu`);
    }
    reqTexte(a, prefixe, "marque", errs);
    reqTexte(a, prefixe, "produit", errs);
    if (a.variante !== undefined) reqTexte(a, prefixe, "variante", errs);
    reqNombre(a, prefixe, "masse_g", errs);
    if (a.retire !== undefined && typeof a.retire !== "boolean") {
      errs.push(`${prefixe}.retire : booléen attendu`);
    }
    if (a.notes !== undefined) reqTexte(a, prefixe, "notes", errs);
    if (a.alias !== undefined) {
      if (!Array.isArray(a.alias) || !a.alias.every(estTexte)) {
        errs.push(`${prefixe}.alias : liste de textes attendue`);
      }
    }
    if (a.verification !== null && typeof a.verification === "object" && !Array.isArray(a.verification)) {
      const v = a.verification;
      if (!STATUTS.includes(v.statut)) {
        errs.push(`${prefixe}.verification.statut : a_verifier ou verifie attendu`);
      } else if (v.statut === "verifie") {
        if (!estTexte(v.le) || !DATE.test(v.le)) {
          errs.push(`${prefixe}.verification.le : date exigée pour une entrée verifie`);
        }
        const s = a.source;
        if (s === null || typeof s !== "object" || Array.isArray(s)) {
          errs.push(`${prefixe}.source : exigée pour une entrée verifie`);
        } else {
          if (!SOURCES.includes(s.type)) errs.push(`${prefixe}.source.type : type de source inconnu`);
          if (!estTexte(s.url) || s.url.length === 0) errs.push(`${prefixe}.source.url : exigée pour une entrée verifie`);
          if (!estTexte(s.consulte_le) || !DATE.test(s.consulte_le)) {
            errs.push(`${prefixe}.source.consulte_le : date exigée pour une entrée verifie`);
          }
        }
      }
    } else {
      errs.push(`${prefixe}.verification : objet avec statut attendu`);
    }

    if (CATEGORIES.includes(a.categorie)) verifierBloc(a, prefixe, errs);
  });

  // Le registre : aucun id ne disparaît jamais du catalogue.
  for (const id of idsRegistre) {
    if (!vus.has(id)) errs.push(`id « ${id} » : présent dans le registre mais absent des articles (un id ne disparaît jamais ; utilisez « retire »)`);
  }

  return errs;
}

// Arrête la vérification d'un article dont un champ obligatoire de base manque,
// pour ne pas noyer la sortie d'erreurs dérivées.
function errorsEarly(errs, prefixe, a) {
  for (const champ of ["id", "categorie", "marque", "produit", "masse_g", "verification"]) {
    if (!(champ in a)) return true;
  }
  return false;
}

function reqTexte(a, prefixe, champ, errs) {
  if (!estTexte(a[champ]) || a[champ].length === 0) errs.push(`${prefixe}.${champ} : texte attendu`);
}
function reqNombre(a, prefixe, champ, errs) {
  if (!positif(a[champ])) errs.push(`${prefixe}.${champ} : nombre > 0 attendu`);
}

// Exécution directe : vérifie le catalogue du dépôt (ou le chemin donné) et sort OK/erreurs.
if (import.meta.url === `file://${process.argv[1]}`) {
  const fs = await import("node:fs");
  const path = await import("node:path");
  const fichier = process.argv[2] ?? path.resolve(import.meta.dirname, "../crates/pyren3d-viewer/donnees/catalogue-equipements.v1.json");
  const dir = path.dirname(fichier);
  const registre = path.join(dir, "catalogue-equipements.ids.txt");
  try {
    const catalogue = JSON.parse(fs.readFileSync(fichier, "utf8"));
    const idsList = fs.existsSync(registre)
      ? fs.readFileSync(registre, "utf8").split("\n").map((l) => l.trim()).filter((l) => l.length > 0)
      : [];
    const errs = verify(catalogue, idsList);
    if (errs.length === 0) {
      console.log(`OK — ${catalogue.articles.length} articles, révision ${catalogue.revision} (${path.basename(fichier)})`);
    } else {
      for (const e of errs) console.error(`ERREUR — ${e}`);
      console.error(`\n${errs.length} erreur(s) dans ${path.basename(fichier)}`);
      process.exit(1);
    }
  } catch (e) {
    console.error(`ERREUR — ${fichier} : ${e.message}`);
    process.exit(1);
  }
}
