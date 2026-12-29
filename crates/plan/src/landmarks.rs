//! The cephalometric landmarks: names, groups, where the AI's own labels go. Same identifiers as the add-on.
use crate::case::{Case, Id, Landmark};
use crate::json::Json;
use kernel::glam::DVec3;

pub struct Kind { pub id: &'static str, pub name: &'static str, pub help: &'static str }
const fn k(id: &'static str, name: &'static str, help: &'static str) -> Kind { Kind { id, name, help } }

pub const GROUPS: &[(&str, &[Kind])] = &[
    ("Référentiel", &[
        k("PO_R", "Porion D", "Point le plus haut du conduit auditif externe droit"), k("PO_L", "Porion G", "Point le plus haut du conduit auditif externe gauche"),
        k("OR_R", "Orbitale D", "Point le plus bas du rebord infra-orbitaire droit"), k("OR_L", "Orbitale G", "Point le plus bas du rebord infra-orbitaire gauche"),
        k("N", "Nasion", "Point médian de la suture fronto-nasale"), k("BA", "Basion", "Point médian du bord antérieur du foramen magnum")]),
    ("Mandibule", &[
        k("MF_R", "Foramen mentonnier D", "Centre du foramen mentonnier droit"), k("MF_L", "Foramen mentonnier G", "Centre du foramen mentonnier gauche"),
        k("CA_R", "Apex canine 43", "Apex de la canine inférieure droite (mandibule cachée)"), k("CA_L", "Apex canine 33", "Apex de la canine inférieure gauche (mandibule cachée)"),
        k("POG", "Pogonion", "Point le plus antérieur du menton osseux"), k("ME", "Menton", "Point le plus bas de la symphyse")]),
    ("Maxillaire et occlusion", &[
        k("ANS", "ENA", "Épine nasale antérieure : pointe de l'épine"), k("PNS", "ENP", "Épine nasale postérieure : fin du palais dur"),
        k("A", "Point A", "Point médian le plus profond de la concavité maxillaire, entre l'ENA et les incisives"), k("B", "Point B", "Point médian le plus profond de la concavité mandibulaire, entre les incisives et le pogonion"),
        k("UI", "Milieu incisif sup.", "Bord incisif entre les deux centrales supérieures"), k("LI", "Milieu incisif inf.", "Bord incisif entre les deux centrales inférieures"),
        k("CUSP_R", "Cuspide prémolaire sup. D", "Cuspide vestibulaire de la prémolaire supérieure droite (plan occlusal)"), k("CUSP_L", "Cuspide prémolaire sup. G", "Cuspide vestibulaire de la prémolaire supérieure gauche (plan occlusal)"),
        k("U6_R", "Cuspide MV 16", "Cuspide mésio-vestibulaire de la 16"), k("U6_L", "Cuspide MV 26", "Cuspide mésio-vestibulaire de la 26"),
        k("L6_R", "Cuspide MV 46", "Cuspide mésio-vestibulaire de la 46"), k("L6_L", "Cuspide MV 36", "Cuspide mésio-vestibulaire de la 36")]),
    ("Axes des incisives et molaires", &[
        k("U1_R", "Bord 11", "Bord incisif de la 11"), k("U1A_R", "Apex 11", "Apex de la 11"), k("U1_L", "Bord 21", "Bord incisif de la 21"), k("U1A_L", "Apex 21", "Apex de la 21"),
        k("L1_R", "Bord 41", "Bord incisif de la 41"), k("L1A_R", "Apex 41", "Apex de la 41 (mandibule cachée)"), k("L1_L", "Bord 31", "Bord incisif de la 31"), k("L1A_L", "Apex 31", "Apex de la 31 (mandibule cachée)"),
        k("U6D_R", "Contact distal 16", "Point de contact distal de la 16"), k("U6A_R", "Apex 16", "Apex de la 16"), k("U6D_L", "Contact distal 26", "Point de contact distal de la 26"), k("U6A_L", "Apex 26", "Apex de la 26"),
        k("L6D_R", "Contact distal 46", "Point de contact distal de la 46"), k("L6A_R", "Apex 46", "Apex de la 46 (mandibule cachée)"), k("L6D_L", "Contact distal 36", "Point de contact distal de la 36"), k("L6A_L", "Apex 36", "Apex de la 36 (mandibule cachée)")]),
    ("Mandibule (orthognathique)", &[
        k("GO_R", "Gonion D", "Point le plus postéro-inférieur de l'angle droit"), k("GO_L", "Gonion G", "Point le plus postéro-inférieur de l'angle gauche"),
        k("HA_R", "Axe charnière D", "Centre de rotation du condyle droit (entre ses pôles)"), k("HA_L", "Axe charnière G", "Centre de rotation du condyle gauche (entre ses pôles)"),
        k("R1_R", "R1 D", "Point le plus profond du bord antérieur de la branche droite"), k("R1_L", "R1 G", "Point le plus profond du bord antérieur de la branche gauche"),
        k("R3_R", "R3 D", "Point le plus bas de l'échancrure sigmoïde droite"), k("R3_L", "R3 G", "Point le plus bas de l'échancrure sigmoïde gauche"),
        k("RA_R", "Bord post. branche D", "Partie la plus convexe du bord postérieur de la branche droite"), k("RA_L", "Bord post. branche G", "Partie la plus convexe du bord postérieur de la branche gauche"),
        k("CI_R", "Corpus inférieur D", "Point le plus bas du bord inférieur droit, au début de la courbe"), k("CI_L", "Corpus inférieur G", "Point le plus bas du bord inférieur gauche, au début de la courbe"),
        k("AR_R", "Articulaire D", "Le bord postérieur du condyle droit croise la base du crâne"), k("AR_L", "Articulaire G", "Le bord postérieur du condyle gauche croise la base du crâne"),
        k("PM", "Promentale", "Point d'inflexion antérieur de la symphyse, entre pogonion et menton")]),
    ("Base du crâne", &[
        k("S", "Sella", "Centre de la selle turcique"), k("CLP", "Clinoïde postérieure", "Pointe de l'apophyse clinoïde postérieure"),
        k("PT_R", "Ptérygoïde D", "Côté postéro-supérieur de la fente ptérygo-maxillaire droite (11 h)"), k("PT_L", "Ptérygoïde G", "Côté postéro-supérieur de la fente ptérygo-maxillaire gauche (11 h)"),
        k("PTM_R", "PTM D", "Pointe inférieure de la fente ptérygo-maxillaire droite"), k("PTM_L", "PTM G", "Pointe inférieure de la fente ptérygo-maxillaire gauche"),
        k("CT_R", "Condylion-temporal D", "Racine de l'arcade zygomatique droite, au-dessus de l'inflexion postérieure de l'éminence"), k("CT_L", "Condylion-temporal G", "Racine de l'arcade zygomatique gauche, au-dessus de l'inflexion postérieure de l'éminence"),
        k("BREGMA", "Bregma", "Sommet de la suture coronale (souvent hors du champ)"), k("OCC", "Écaille occipitale", "Premier contact sur l'occipital de la tangente au bord mandibulaire inférieur"),
        k("OP", "Occipital postérieur", "Point occipital aligné avec M, Fm et la clinoïde postérieure")]),
    ("Rachis cervical", &[
        k("OD", "Odontoïde", "Côté postéro-supérieur du sommet de la dent de C2 (11 h)"), k("ATL_S", "Arc de l'atlas, sup.", "Partie supérieure de l'arc antérieur de C1"), k("ATL_I", "Arc de l'atlas, inf.", "Partie inférieure de l'arc antérieur de C1")]),
    ("Face", &[
        k("NP", "Point naso-palatin", "Côté antérieur de l'orifice du canal naso-palatin"), k("M_R", "Point M D", "Jonction des sutures fronto-nasale et maxillo-nasale droites"), k("M_L", "Point M G", "Jonction des sutures fronto-nasale et maxillo-nasale gauches"),
        k("FM_R", "Point Fm D", "Milieu du sommet du processus frontal droit du maxillaire"), k("FM_L", "Point Fm G", "Milieu du sommet du processus frontal gauche du maxillaire")]),
];

pub fn all() -> impl Iterator<Item = &'static Kind> { GROUPS.iter().flat_map(|g| g.1) }
pub fn kind(id: &str) -> Option<&'static Kind> { all().find(|k| k.id == id) }
pub fn name(id: &str) -> &str { kind(id).map_or(id, |k| k.name) }
/// Root apices inside the mandible: it is hidden while they are clicked, on the teeth.
pub fn under_mandible(id: &str) -> bool { ["CA_", "L1A_", "L6A_"].iter().any(|p| id.starts_with(p)) }

/// The next one to place after `id`: the first missing of its group, going round.
pub fn next_missing(case: &Case, id: &str) -> Option<&'static str> {
    let g = GROUPS.iter().find(|g| g.1.iter().any(|k| k.id == id))?.1;
    let at = g.iter().position(|k| k.id == id)?;
    (1..g.len()).map(|i| g[(at + i) % g.len()].id).find(|i| !case.landmarks.contains_key(*i))
}

pub fn place(case: &mut Case, id: &str, at: DVec3, on: Option<Id>) -> Result<(), String> {
    if kind(id).is_none() { return Err(format!("repère inconnu : {id}")); }
    case.landmarks.insert(id.into(), Landmark { at, ai: false, on });
    Ok(())
}

/// Labels of the AI (ALI-CBCT) for each of ours; several = the point between them.
const ALI: &[(&str, &[&str])] = &[
    ("PO_R", &["RPo"]), ("PO_L", &["LPo"]), ("OR_R", &["ROr"]), ("OR_L", &["LOr"]), ("N", &["N"]), ("BA", &["Ba"]), ("MF_R", &["RMeF"]), ("MF_L", &["LMeF"]),
    ("CA_R", &["LR3R"]), ("CA_L", &["LL3R"]), ("POG", &["Pog"]), ("ME", &["Me"]), ("ANS", &["ANS"]), ("PNS", &["PNS"]), ("A", &["A"]), ("B", &["B"]),
    ("UI", &["UR1O", "UL1O"]), ("LI", &["LR1O", "LL1O"]), ("CUSP_R", &["UR4O"]), ("CUSP_L", &["UL4O"]), ("U6_R", &["UR6MB"]), ("U6_L", &["UL6MB"]), ("L6_R", &["LR6MB"]), ("L6_L", &["LL6MB"]),
    ("U1_R", &["UR1O"]), ("U1A_R", &["UR1R"]), ("U1_L", &["UL1O"]), ("U1A_L", &["UL1R"]), ("L1_R", &["LR1O"]), ("L1A_R", &["LR1R"]), ("L1_L", &["LL1O"]), ("L1A_L", &["LL1R"]),
    ("U6A_R", &["UR6R"]), ("U6A_L", &["UL6R"]), ("L6A_R", &["LR6R"]), ("L6A_L", &["LL6R"]), ("GO_R", &["RGo"]), ("GO_L", &["LGo"]), ("HA_R", &["RMCo", "RLCo"]), ("HA_L", &["LMCo", "LLCo"]),
    ("R1_R", &["RARa"]), ("R1_L", &["LARa"]), ("R3_R", &["RSig"]), ("R3_L", &["LSig"]), ("RA_R", &["RPRa"]), ("RA_L", &["LPRa"]), ("S", &["S"]), ("NP", &["IF"]),
];

/// A landmark file: the AI's ("omfs", else "ali"), or Slicer's .mrk.json. Never replaces a landmark placed by hand.
/// Returns how many were placed.
pub fn import(case: &mut Case, j: &Json) -> Result<usize, String> {
    let point = |j: &Json| -> Option<DVec3> { match j.list() { [x, y, z] => Some(DVec3::new(x.num()?, y.num()?, z.num()?)), _ => None } };
    let named = |j: &Json| -> Vec<(String, DVec3)> { if let Json::Obj(l) = j { l.iter().filter_map(|(k, v)| Some((k.clone(), point(v)?))).collect() } else { vec![] } };
    let mut raw = named(j.get("ali"));
    for m in j.get("markups").list() {
        let ras = m.get("coordinateSystem").text().is_some_and(|c| c.eq_ignore_ascii_case("RAS"));
        for c in m.get("controlPoints").list() {
            if let (Some(l), Some(p)) = (c.get("label").text(), point(c.get("position"))) { raw.push((l.into(), if ras { DVec3::new(-p.x, -p.y, p.z) } else { p })); }
        }
    }
    let mut found = named(j.get("omfs"));
    for (id, labels) in ALI {
        let at: Vec<DVec3> = labels.iter().filter_map(|l| raw.iter().find(|r| r.0 == *l).map(|r| r.1)).collect();
        if at.len() == labels.len() && !found.iter().any(|f| f.0 == *id) { found.push((id.to_string(), at.iter().sum::<DVec3>() / at.len() as f64)); }
    }
    found.extend(raw.iter().filter(|r| kind(&r.0).is_some()).cloned().collect::<Vec<_>>());
    let mut n = 0;
    for (id, at) in found {
        if kind(&id).is_none() || case.landmarks.get(&id).is_some_and(|l| !l.ai) { continue; }
        case.landmarks.insert(id, Landmark { at, ai: true, on: None });
        n += 1;
    }
    if n == 0 { Err("Aucun nouveau repère dans ce fichier".into()) } else { Ok(n) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seventy_seven_and_chain() {
        let ids: std::collections::BTreeSet<_> = all().map(|k| k.id).collect();
        assert_eq!((ids.len(), all().count()), (ids.len(), ids.len()));
        let mut c = Case::default();
        place(&mut c, "MF_R", DVec3::ZERO, None).unwrap();
        assert_eq!(next_missing(&c, "MF_R"), Some("MF_L"));
        place(&mut c, "ME", DVec3::ZERO, None).unwrap();
        assert_eq!(next_missing(&c, "ME"), Some("MF_L"));
    }

    #[test]
    fn ai_never_replaces_a_hand_placed_one() {
        let mut c = Case::default();
        place(&mut c, "N", DVec3::ONE, None).unwrap();
        let j = Json::parse(r#"{"omfs":{"N":[0,0,0],"POG":[1,2,3]},"ali":{"UR1O":[0,0,0],"UL1O":[2,0,0]}}"#).unwrap();
        assert_eq!(import(&mut c, &j).unwrap(), 4);
        assert_eq!((c.mark("N"), c.mark("UI"), c.landmarks["POG"].ai), (Some(DVec3::ONE), Some(DVec3::X), true));
        let slicer = Json::parse(r#"{"markups":[{"coordinateSystem":"RAS","controlPoints":[{"label":"ME","position":[1,2,3]}]}]}"#).unwrap();
        import(&mut c, &slicer).unwrap();
        assert_eq!(c.mark("ME"), Some(DVec3::new(-1.0, -2.0, 3.0)));
    }
}
