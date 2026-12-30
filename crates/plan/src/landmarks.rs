//! The cephalometric landmarks: names and groups, the ones the surgeon keeps (2026-12-29). Same identifiers as the add-on.
use crate::case::{Case, Id, Landmark};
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
        k("CUSP_R", "Cuspide prémolaire sup. D", "Cuspide vestibulaire de la prémolaire supérieure droite (plan occlusal)"), k("CUSP_L", "Cuspide prémolaire sup. G", "Cuspide vestibulaire de la prémolaire supérieure gauche (plan occlusal)")]),
    ("Molaires (assise de l'occlusion)", &[
        k("U6_R", "Cuspide MV 16", "Cuspide mésio-vestibulaire de la 16"), k("U6_L", "Cuspide MV 26", "Cuspide mésio-vestibulaire de la 26"),
        k("L6_R", "Fosse MB 46", "Fosse mésio-buccale de la 46, où vient la cuspide mésio-vestibulaire de la 16"), k("L6_L", "Fosse MB 36", "Fosse mésio-buccale de la 36, où vient la cuspide mésio-vestibulaire de la 26")]),
    ("Mandibule (orthognathique)", &[
        k("GO_R", "Gonion D", "Point le plus postéro-inférieur de l'angle droit"), k("GO_L", "Gonion G", "Point le plus postéro-inférieur de l'angle gauche"),
        k("HA_R", "Axe charnière D", "Centre de rotation du condyle droit (entre ses pôles)"), k("HA_L", "Axe charnière G", "Centre de rotation du condyle gauche (entre ses pôles)"),
        k("R1_R", "R1 D", "Point le plus profond du bord antérieur de la branche droite"), k("R1_L", "R1 G", "Point le plus profond du bord antérieur de la branche gauche"),
        k("R3_R", "R3 D", "Point le plus bas de l'échancrure sigmoïde droite"), k("R3_L", "R3 G", "Point le plus bas de l'échancrure sigmoïde gauche")]),
    ("Base du crâne", &[
        k("S", "Sella", "Centre de la selle turcique"), k("CLP", "Clinoïde postérieure", "Pointe de l'apophyse clinoïde postérieure"),
        k("PT_R", "Ptérygoïde D", "Côté postéro-supérieur de la fente ptérygo-maxillaire droite (11 h)"), k("PT_L", "Ptérygoïde G", "Côté postéro-supérieur de la fente ptérygo-maxillaire gauche (11 h)"),
        k("PTM_R", "PTM D", "Pointe inférieure de la fente ptérygo-maxillaire droite"), k("PTM_L", "PTM G", "Pointe inférieure de la fente ptérygo-maxillaire gauche"),
        k("BREGMA", "Bregma", "Sommet de la suture coronale (souvent hors du champ)")]),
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
pub fn under_mandible(id: &str) -> bool { id.starts_with("CA_") }

/// The next one to place after `id`: the first missing of its group, going round.
pub fn next_missing(case: &Case, id: &str) -> Option<&'static str> {
    let g = GROUPS.iter().find(|g| g.1.iter().any(|k| k.id == id))?.1;
    let at = g.iter().position(|k| k.id == id)?;
    (1..g.len()).map(|i| g[(at + i) % g.len()].id).find(|i| !case.landmarks.contains_key(*i))
}

pub fn place(case: &mut Case, id: &str, at: DVec3, on: Option<Id>) -> Result<(), String> {
    if kind(id).is_none() { return Err(format!("repère inconnu : {id}")); }
    case.landmarks.insert(id.into(), Landmark { at, ai: false, on });
    crate::occlusion::landmark_moved(case, id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn once_each_and_chain() {
        let ids: std::collections::BTreeSet<_> = all().map(|k| k.id).collect();
        assert_eq!((ids.len(), all().count()), (ids.len(), ids.len()));
        let mut c = Case::default();
        place(&mut c, "MF_R", DVec3::ZERO, None).unwrap();
        assert_eq!(next_missing(&c, "MF_R"), Some("MF_L"));
        place(&mut c, "ME", DVec3::ZERO, None).unwrap();
        assert_eq!(next_missing(&c, "ME"), Some("MF_L"));
    }

    /// A case saved with the former list still opens; what left the list stays in the file.
    #[test]
    fn a_landmark_of_the_former_list_comes_back() {
        let mut c = Case::default();
        for id in ["U1_R", "OCC", "L6_R"] { c.landmarks.insert(id.into(), Landmark { at: DVec3::new(1.0, 2.0, 3.0), ai: false, on: None }); }
        let r = crate::file::from_bytes(&crate::file::to_bytes(&c, &Default::default()).unwrap()).unwrap();
        assert!(r.landmarks == c.landmarks);
        assert_eq!(["U1_R", "OCC", "L6_R"].map(|i| kind(i).is_some()), [false, false, true]);
        assert_eq!(name("L6_R"), "Fosse MB 46");
    }
}
