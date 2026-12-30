//! Clinical and hardware defaults, in one place: the add-on's `params.py`, value for value. Lengths in mm, angles in degrees.
//! TO CONFIRM: to be checked with a supervisor before clinical use. Each one can be changed in the panel for a given case.

/// The key that goes with the shortcuts on this computer, as written in the panels
pub const CMD: &str = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };

/// mm: CBCT teeth surface this far outside the bone counts as crown
pub const REG_CROWN_BONE_CLEARANCE: f64 = 1.5;
/// mm: scan vertices this close to the CBCT crowns are suggested
pub const REG_SUGGEST_DISTANCE: f64 = 1.0;
/// mm, working target for mean / RMS on crowns (literature ~0.3 mm)
pub const REG_TARGET_ERROR: f64 = 0.3;
/// mm, warn above (self-chosen safety margin), TO CONFIRM
pub const REG_WARN_ERROR: f64 = 0.5;
/// crown vertices used per ICP iteration
pub const ICP_SAMPLES: usize = 5000;
pub const ICP_MAX_ITERATIONS: usize = 60;
/// mm: farther closest points are ignored (gingiva, artefacts)
pub const ICP_MAX_PAIR_DISTANCE: f64 = 2.0;
/// mm, cut below the midpoint of the mental foramina
pub const CUT_BELOW_FORAMINA: f64 = 5.0;
/// deg relative to Frankfort, + = cut rises anteriorly
pub const CUT_PROFILE_ANGLE: f64 = 0.0;
/// deg, + = patient's left side higher
pub const CUT_FRONTAL_ANGLE: f64 = 0.0;
/// mm behind each mental foramen (surgeon 2026-11-18: far enough to cover the whole chin)
pub const CUT_POSTERIOR_EXTENT: f64 = 30.0;
/// mm to the inferior alveolar nerve canal, TO CONFIRM
pub const NERVE_SAFETY_MARGIN: f64 = 4.0;
/// Is the nerve canal seen in the CBCT? (essais/canal_lu, 2026-12-30.) mm between two places looked at
pub const CANAL_STEP: f64 = 0.5;
/// mm from the middle of the canal: its inside up to here, its wall between these two
pub const CANAL_INSIDE: f64 = 0.7;
pub const CANAL_WALL: [f64; 2] = [0.6, 1.8];
/// part of the directions around it that must meet a wall
pub const CANAL_SHARE: f64 = 0.8;
/// a wall is brighter than the inside by this part of the cortex's contrast at least
pub const CANAL_LEAST: f64 = 0.08;
/// part of the false canals drawn in the same bone that may pass for real ones: this sets how clear a wall must be
pub const CANAL_LUCKY: f64 = 0.05;
/// mm of canal looked at together; shorter stretches read are not kept; shorter ones missed between two are filled
pub const CANAL_OVER: f64 = 3.0;
pub const CANAL_RUN: f64 = 5.0;
pub const CANAL_GAP: f64 = 2.0;
/// colour of the canal where the CBCT does not show it
pub const CANAL_GUESSED: [f32; 4] = [0.10, 0.92, 0.92, 1.0];
/// mm to the tooth roots, TO CONFIRM
pub const ROOT_SAFETY_MARGIN: f64 = 3.0;
/// mm, yellow star below each mental foramen
pub const STAR_BELOW_FORAMEN: f64 = 5.0;
/// opacity of the bone while the genioplasty cut is placed: the nerve canal shows through
pub const CUT_BONE_ALPHA: f64 = 0.45;
/// opacity of the mandible while the chin is moved and screws are placed
pub const MOVE_BONE_ALPHA: f64 = 0.6;
/// opacity of the chin segment shown where it was before its movement
pub const CHIN_GHOST_ALPHA: f64 = 0.4;
/// mm, guide body away from the saw path
pub const GUIDE_THICKNESS: f64 = 3.0;
/// Smoothing passes on the outside face only of an extracted guide.
pub const GUIDE_SMOOTH: usize = 10;
/// mm, free workshop: two pieces nearer than this are made to touch when they are united
pub const JOIN_GAP: f64 = 1.0;
/// mm, grid the filler between two pieces is computed on; a fifth of the gap when that is finer, never below the second
pub const JOIN_VOXEL: f64 = 0.2;
pub const JOIN_VOXEL_MIN: f64 = 0.05;
/// mm, how far a piece brought against another goes into it, so that the two hold
pub const JOIN_BITE: f64 = 0.05;
/// mm, how far cleaning the seams of a union may move the surface
pub const JOIN_TIDY: f64 = 0.001;
/// mm, sizes of a new cylinder (diameter, length), block and ball
pub const FORM_CYLINDER: [f64; 2] = [5.0, 20.0];
pub const FORM_BLOCK: [f64; 3] = [20.0, 20.0, 10.0];
pub const FORM_BALL: f64 = 10.0;
/// mm, strap: width, thickness, rounding of its edges, and how far it sinks into the part so that the two unite
pub const STRAP_WIDTH: f64 = 10.0;
pub const STRAP_THICKNESS: f64 = 3.0;
pub const STRAP_EDGE: f64 = 1.0;
pub const STRAP_SINK: f64 = 0.5;
pub const STRAP_COLOR: [f32; 4] = [0.45, 0.75, 0.60, 1.0];
/// mm, shell around an object: its gap, the width of the hollows it passes over, and how much further than its own
/// thickness from anything measured it counts as invented
pub const WRAP_GAP: f64 = 1.0;
pub const WRAP_SMOOTH: f64 = 40.0;
pub const WRAP_INVENTED: f64 = 3.0;
pub const WRAP_COLOR: [f32; 4] = [0.80, 0.76, 0.62, 1.0];
pub const WRAP_INVENTED_COLOR: [f32; 4] = [0.66, 0.36, 0.86, 1.0];
/// mm, stand under a part: height, how far it goes past it, how far the part sinks into it
pub const STAND_HEIGHT: f64 = 5.0;
pub const STAND_MARGIN: f64 = 3.0;
pub const STAND_SINK: f64 = 1.5;
/// mm, a painted zone pushed out or in
pub const ZONE_PUSH: f64 = 1.0;
/// mm, how far lightening a mesh may move its surface
pub const LIGHTEN_TOLERANCE: f64 = 0.02;
/// mm³, a loose piece smaller than this is a crumb
pub const CRUMB_VOLUME: f64 = 1.0;
/// Strength of the one pass that smooths all that is not protected.
pub const POLISH_STRENGTH: f32 = 0.5;
/// The outer edge of a guide circled by points is levelled over this length (mm).
pub const GUIDE_EDGE: f64 = 3.0;
/// mm gap between bone and guide (fit)
pub const GUIDE_CLEARANCE: f64 = 0.1;
/// deg, "linked flat faces": stops at the rim of the guide
pub const SELECT_FLAT_ANGLE: f64 = 40.0;
/// cuts per edge of "Densifier la sélection" (1 = each triangle into 4)
pub const DENSIFY_CUTS: usize = 1;
/// mm added to the clearance: what is joined to a guide stops this far inside its fitting face, which stays as it is
pub const GUIDE_FIT_MARGIN: f64 = 0.05;
/// mm around a guide where the bone is kept clear of what is joined to it
pub const GUIDE_FIT_REACH: f64 = 25.0;
/// mm, voxel size when remeshing a guide watertight
pub const GUIDE_REMESH_VOXEL: f64 = 0.2;
/// mm, teeth + bone in one model: thinner gaps around the roots are filled
pub const TOOTH_BONE_GAP: f64 = 1.0;
/// mm, grid of the distances the filler is computed on
pub const TOOTH_BONE_VOXEL: f64 = 0.2;
/// mm across: what is smaller is not made an object when a file is taken apart
pub const SPLIT_CRUMB: f64 = 2.0;
/// objects made at most from one file; the smallest go with the crumbs
pub const SPLIT_MOST: usize = 60;
/// one after the other, so that neighbours are told apart
pub const SPLIT_COLORS: [[f32; 4]; 8] = [[0.90, 0.78, 0.66, 1.0], [0.45, 0.68, 0.92, 1.0], [0.95, 0.62, 0.35, 1.0], [0.50, 0.80, 0.55, 1.0], [0.80, 0.55, 0.85, 1.0], [0.92, 0.82, 0.38, 1.0], [0.40, 0.78, 0.78, 1.0], [0.92, 0.55, 0.60, 1.0]];
/// edges: bigger holes of the bone or teeth are not closed (error instead)
pub const TOOTH_BONE_HOLE: usize = 60;
/// mm3: loose crumbs smaller than this are left out of the model
pub const TOOTH_BONE_MIN_PIECE: f64 = 5.0;
/// of the expected volume: under it, the Boolean union did not work
pub const TOOTH_BONE_VOLUME_MIN: f64 = 0.98;
/// mm, side of the plane cut's handle (the cut itself is unbounded)
pub const TRIM_PLANE_SIZE: f64 = 60.0;
/// mm, half-space box behind the plane cut (bigger than any jaw)
pub const TRIM_BOX_SIZE: f64 = 400.0;
/// Erase & Fill: patch edges longer than this x the rim's mean edge are split
pub const ERASE_FILL_EDGE_FACTOR: f64 = 1.5;
/// Erase & Fill: rounds of splitting (each halves the long edges)
pub const ERASE_FILL_REFINE_STEPS: usize = 6;
/// Erase & Fill: membrane smoothing of the patch (its rim never moves)
pub const ERASE_FILL_SMOOTH_ITERATIONS: usize = 200;
/// mm³: loose slivers under this are left out of a printed part (a cube of 0.1 mm)
pub const PART_DUST_VOLUME: f64 = 0.001;
/// mm: guide vertices closer than this to the bone are the intrados (protected when polishing)
pub const GUIDE_PROTECT_DISTANCE: f64 = 1.0;
/// deg, "zones by sharp angle": faces folded more than this start a new zone (case1 cap: 20 splits intrados / outside, 30 merges them)
pub const SCULPT_SHARP_ANGLE: f64 = 20.0;
/// mm, MatrixMANDIBLE sleeve 03.503.045: just under 4 mm, TO MEASURE
pub const SLEEVE_OUTER_DIAMETER: f64 = 4.0;
/// mm added to the sleeve diameter for the tube bore. Test print 2026-11-23: bore 4.10
pub const SLEEVE_FIT_CLEARANCE: f64 = 0.0;
/// mm
pub const SLEEVE_TUBE_LENGTH: f64 = 5.0;
/// mm, outer diameter of the drill-sleeve tube (wall = (7.5 - bore) / 2)
pub const SLEEVE_TUBE_DIAMETER: f64 = 7.5;
/// mm the sleeve bore reaches past each end of its tube (opens it cleanly)
pub const SLEEVE_BORE_OVERSHOOT: f64 = 1.0;
/// mm, hole holding the guide to the bone: Synthes 1.85 mm screw + clearance (surgeon 2026-12-07, was 2.0)
pub const FIXATION_HOLE_DIAMETER: f64 = 2.05;
/// mm the fixation hole reaches past the guide on both sides
pub const FIXATION_HOLE_OVERSHOOT: f64 = 1.0;
/// mm, irrigation hole: water reaches the drill through the guide, TO TEST (print)
pub const IRRIGATION_DIAMETER: f64 = 2.0;
/// mm the irrigation hole reaches past each clicked end (opens cleanly)
pub const IRRIGATION_OVERSHOOT: f64 = 1.0;
/// mm, DePuy Synthes MatrixMANDIBLE 2.4 mm self-tapping, non-locking, 20-40 mm
pub const SCREW_DIAMETER: f64 = 2.4;
/// gold, like the titanium screws in the planning images
pub const SCREW_COLOUR: [f32; 4] = [0.85, 0.65, 0.15, 1.0];
/// mm: smallest diameter or length a workshop cylinder can be dragged to
pub const CYLINDER_MIN_SIZE: f64 = 0.5;
/// mm: cone diameter at the osteotomy plane
pub const PIN_BASE_DIAMETER: f64 = 4.0;
/// mm: cone diameter at the tip
pub const PIN_TIP_DIAMETER: f64 = 3.0;
/// mm the cone goes into the female, below the plane
pub const PIN_CONE_LENGTH: f64 = 5.0;
/// mm radial between pin and bore (0.10 printed too tight, surgeon 2026-11-07), TO TEST (print)
pub const PIN_CLEARANCE: f64 = 0.25;
/// mm left under the tip: the shoulder on the plane is the only stop
pub const PIN_TIP_GAP: f64 = 0.3;
/// mm of boss around the bore
pub const PIN_WALL: f64 = 2.0;
/// mm of boss under the bore
pub const PIN_FLOOR: f64 = 1.5;
/// mm the boss sinks into the guide surface where clicked
pub const PIN_EMBED: f64 = 1.0;
/// mm: the pin above the plane, resting on the boss top
pub const PIN_SHOULDER_DIAMETER: f64 = 6.0;
/// mm of pin above the plane, up to the arm
pub const PIN_BACK_LENGTH: f64 = 2.0;
/// mm: where a male sits in the guide's body, the guide is hollowed this far
pub const PIN_MALE_CHANNEL: f64 = 15.0;
/// mm: the tube from the cap to the pin's back
pub const PIN_ARM_DIAMETER: f64 = 4.0;
/// mm, bone rest (appui osseux): block length along the arm (its width = the arm's Ø)
pub const BONE_REST_THICKNESS: f64 = 4.0;
/// mm left between the bone rest and the bone (0 = exact contact), TO TEST (print)
pub const BONE_REST_GAP: f64 = 0.0;
/// mm: the rest's whole footprint stays this far above the osteotomy plane (saw kerf)
pub const BONE_REST_CUT_MARGIN: f64 = 1.0;
/// px: "Zone visible" brush radius on screen
pub const VISIBLE_BRUSH_RADIUS: usize = 30;
/// mm: "Renfort entre deux points", a tube clicked between two points of any object (surgeon 2026-12-17)
pub const REINFORCE_DIAMETER: f64 = 8.0;
/// mm: its ends flare out by this much and lie on the surface (a smooth join, like Meshmixer's Add Tube)
pub const REINFORCE_FILLET: f64 = 2.0;
/// deg: the flare only lies on surface facing like the clicked one (never wraps round a rim)
pub const REINFORCE_SAME_FACE: f64 = 60.0;
/// the tube's end closes this fraction of the thickness under the click deep at most (never through a thin ramus)
pub const REINFORCE_CAP_DEPTH: f64 = 0.4;
/// mm between the rings of the flared ends
pub const REINFORCE_RING_STEP: f64 = 0.25;
/// mm: the brace tying two neighbouring arms together (surgeon 2026-12-14), TO TEST (print)
pub const PIN_BRACE_DIAMETER: f64 = 4.0;
/// where the brace meets each arm: 0 = at the cap, 1 = at the pin's back
pub const PIN_BRACE_AT: f64 = 0.5;
/// mm: a brace closer than this to the bone is reported (it would rest on or cut into it)
pub const PIN_BRACE_BONE_CLEARANCE: f64 = 0.5;
/// mm between the rays that fit the rest's foot to the bone surface
pub const BONE_REST_GRID: f64 = 0.25;
/// mm removed along the open border of each arch scan (first step of the seating)
pub const OCC_TRIM_BAND: f64 = 1.0;
/// degrees: a border tip sharper than this is a spike, removed
pub const OCC_TRIM_SPIKE_ANGLE: f64 = 60.0;
/// %: loose pieces smaller than this share of the arch area are removed
pub const OCC_TRIM_MIN_ISLAND: f64 = 2.0;
/// mm: overlap limit canine to canine (grinding there is avoided)
pub const OCC_TOLERATED_ANTERIOR: f64 = 0.0;
/// mm: overlap limit on the premolars and molars (less is better)
pub const OCC_TOLERATED_POSTERIOR: f64 = 0.2;
/// mm behind the upper canine tip: the distal slope of the canine stays anterior
pub const OCC_CANINE_ZONE_MARGIN: f64 = 3.5;
/// meshes whose BVH, distance grid and samples stay in memory
pub const OCC_CACHE_SIZE: usize = 12;
/// mm: points this close to their overlap limit are held by the solver
pub const OCC_LIMIT_BAND: f64 = 0.5;
/// how hard a held point resists, vs springs + magnet (1.0)
pub const OCC_LIMIT_STIFFNESS: f64 = 1000.0;
/// mm: overlap this close to its limit still reads as within it (sampling)
pub const OCC_LIMIT_MARGIN: f64 = 0.05;
/// rounds per iteration to catch every point that would pass its limit
pub const OCC_LIMIT_ROUNDS: usize = 30;
/// mm: closer than this counts as an occlusal contact (green)
pub const OCC_CONTACT: f64 = 0.3;
/// mm: yellow / orange / red bands, magenta beyond the last
pub const OCC_OVERLAP_STEPS: [f64; 3] = [0.4, 0.75, 1.0];
/// mm: usual grinding stays around 0.3 - 0.4 mm: warn above
pub const OCC_OVERLAP_RARE: f64 = 0.4;
/// mm: grinding rarely goes beyond this: alert above
pub const OCC_OVERLAP_MAX: f64 = 0.75;
/// mm: gaps beyond this are grey (no contact)
pub const OCC_GAP_FAR: f64 = 1.0;
/// mm²: max overlap is the depth reached over at least this area (ignores lone spikes)
pub const OCC_OVERLAP_MIN_AREA: f64 = 0.1;
/// mm: farther surfaces are ignored by the contact search (= depth of the distance grid)
pub const OCC_SEARCH_DISTANCE: f64 = 4.0;
/// mm: cell of the distance grid built once per arch (read in one go, not point by point)
pub const OCC_GRID_CELL: f64 = 0.75;
/// mm: closer than this to the other arch, a distance is recomputed exactly (contacts, limits)
pub const OCC_EXACT_BAND: f64 = 0.75;
/// vertices per arch used by the spring solver
pub const OCC_SAMPLES: usize = 4000;
/// mm: a molar landmark farther than this from its scan does not make a spring
pub const OCC_POINT_REACH: f64 = 2.0;
/// a canine spring pulls this many times harder than another spring
pub const OCC_CANINE_WEIGHT: f64 = 3.0;
/// %: springs' share of the guidance; the rest is the magnet (closing the gaps)
pub const OCC_SPRING_SHARE: f64 = 70.0;
/// mm: a spring shorter than this pulls less and less, its share going to the magnet (= magnet range)
pub const OCC_SPRING_RELEASE: f64 = 3.0;
/// share of its pull a released spring keeps at length 0 (so nothing floats away)
pub const OCC_SPRING_RESIDUAL: f64 = 0.1;
/// mm: gaps wider than this are not pulled by the magnet
pub const OCC_MAGNET_RANGE: f64 = 3.0;
/// mm²: contact area right, anterior and left for a stable "tripod"
pub const OCC_TRIPOD_MIN_AREA: f64 = 1.0;
/// full steps (each aims at the equilibrium, shortened only if it does not improve)
pub const OCC_MAX_ITERATIONS: usize = 100;
/// mm and degrees: longest step, so the linearised contacts stay valid
pub const OCC_MAX_STEP: f64 = 2.0;
/// times a step may be halved before the seating is considered settled
pub const OCC_LINE_SEARCH: usize = 4;
/// mm and degrees per iteration: below this the position is stable
pub const OCC_SETTLED: f64 = 0.1;
/// last iterations, on every vertex near the contacts
pub const OCC_FINISH_ITERATIONS: usize = 30;
/// mm: at the end, every vertex this close to the other arch is also held at its overlap limit
pub const OCC_FINISH_BAND: f64 = 1.0;
/// mm: one vertex per cube this size is enough for the overlap limits
pub const OCC_FINISH_SPACING: f64 = 0.2;
/// mm: once the arches are close, only gaps about this wide pull, narrower and narrower: contacts, not the average gap
pub const OCC_CONTACT_WIDTHS: [f64; 3] = [1.5, 0.8, 0.4];
/// share of their pull the springs keep for the last tenths: they bring the arch, the intercuspation finishes
pub const OCC_FINISH_SPRINGS: f64 = 0.05;
/// mm and degrees around the place the springs give: other places tried (forward, sideways, turned)
/// springs needed when the rows of teeth are read on the scans (the canines, for example); 3 otherwise
pub const OCC_MIN_SPRINGS: usize = 2;
pub const OCC_TRY_FORWARD: [f64; 3] = [0.0, -1.5, 1.5];
pub const OCC_TRY_SIDE: [f64; 3] = [0.0, -1.2, 1.2];
pub const OCC_TRY_TURN: [f64; 3] = [0.0, -2.0, 2.0];
/// how many of them are finished
pub const OCC_FINALISTS: usize = 4;
/// mm and degrees: small motions tried around the best place, and how many times over
pub const OCC_NUDGE: f64 = 0.6;
pub const OCC_NUDGE_TURN: f64 = 1.2;
pub const OCC_NUDGE_ROUNDS: usize = 2;
/// mm and times: wedged past the overlap allowed, the arch is lifted this much more and closed again
pub const OCC_LIFT: f64 = 0.2;
pub const OCC_LIFTS: usize = 3;
/// mm the upper arch starts above the lower one's edges and cusps
pub const OCC_START_ABOVE: f64 = 1.0;
/// mm: a place whose springs end this long is worth much less
pub const OCC_SPRING_TRUST: f64 = 1.5;
/// degrees: the two rows of teeth never lean on each other more than this
pub const OCC_MAX_LEAN: f64 = 20.0;
/// mm: usual horizontal and vertical overlap of the incisors, where the arches start without springs
pub const OCC_USUAL_OVERLAP: [f64; 2] = [2.0, 2.0];
/// the seating is computed first, then played back at this frame rate
pub const OCC_PLAYBACK_FPS: usize = 60;
/// mm per frame (and OCC_PLAYBACK_DEG degrees): even speed of the playback
pub const OCC_PLAYBACK_MM: f64 = 0.1;
pub const OCC_PLAYBACK_DEG: f64 = 0.2;
/// mm each side of the midline: anterior contacts, beyond = left / right
pub const OCC_ANTERIOR_HALF_WIDTH: f64 = 15.0;
/// mm between the arches after "flip and place above the lower arch"
pub const OCC_PREPOSITION_GAP: f64 = 5.0;
/// mm beyond the most buccal crown surface (more for a segmental splint)
pub const SPLINT_BUCCAL_MARGIN: f64 = 1.5;
/// mm beyond the most lingual crown surface
pub const SPLINT_LINGUAL_MARGIN: f64 = 1.5;
/// mm the splint reaches onto the teeth, above and below the middle of the bite
pub const SPLINT_DEPTH: f64 = 3.0;
/// mm a cap (chape) reaches down onto the teeth from the occlusal curve
pub const SPLINT_CAP_DEPTH: f64 = 0.8;
/// mm between the blank's vertices (the imprint is only as fine as this; scans: ~0.15)
pub const SPLINT_RESOLUTION: f64 = 0.1;
/// mm between the curve stations where the arch width is measured
pub const SPLINT_MEASURE_STEP: f64 = 1.0;
/// mm: the outline is smoothed over this length along the arch
pub const SPLINT_SMOOTH: f64 = 3.0;
/// mm, splint (not the cap): beyond the most buccal crown surface (surgeon 2026-11-13; more for a segmental splint)
pub const SPLINT_BUCCAL_CLEARANCE: f64 = 0.9;
/// mm, splint: beyond the most lingual crown surface (surgeon 2026-11-13)
pub const SPLINT_LINGUAL_CLEARANCE: f64 = 3.7;
/// mm, splint: the outline is an envelope smoothed over this length (round like the companies')
pub const SPLINT_OUTLINE_SMOOTH: f64 = 9.0;
/// mm, splint: the top / bottom surfaces through the coverage points are smoothed over this length
pub const SPLINT_SURFACE_SMOOTH: f64 = 6.0;
/// deg: the automatic arch centre line is measured in sectors this wide, seen from the arch's middle
pub const SPLINT_ARCH_BIN: f64 = 2.0;
/// deg: and smoothed over this angle
pub const SPLINT_ARCH_SMOOTH: f64 = 12.0;
/// mm between the imprint and the teeth, in every direction (walls too)
pub const SPLINT_CLEARANCE: f64 = 0.1;
/// mm: the splint ends at the last crown point this close to the bite (not the gingiva behind the molars)
pub const SPLINT_END_BAND: f64 = 1.0;
/// mm the splint's end goes past the last tooth of the shorter arch (flush)
pub const SPLINT_END_MARGIN: f64 = 0.0;
/// mm the splint reaches past the most distal coverage point of each side (to that tooth's distal surface; surgeon 2026-12-14)
pub const SPLINT_POINT_END: f64 = 4.0;
/// mm kept on the outline where the teeth meet: a contact hole never cuts the wall (closed mesh)
pub const SPLINT_RIM_MIN: f64 = 0.1;
/// mm radius of the cap's rounded rim (top and bottom edges of the outline); 0 = sharp
pub const SPLINT_EDGE_ROUND: f64 = 1.0;
/// mm, the splint's rounded rim (surgeon 2026-11-13)
pub const SPLINT_SPLINT_EDGE_ROUND: f64 = 0.4;
/// mm around the lower teeth once open (surgeon 2026-12-21); none in occlusion
pub const RELIEF_MARGIN: f64 = 0.3;
/// degrees of opening over which that margin grows
pub const RELIEF_RAMP: f64 = 2.0;
/// degrees between two poses of the lower teeth while they touch the splint
pub const RELIEF_STEP: f64 = 0.1;
/// degrees, once they are clear
pub const RELIEF_COARSE_STEP: f64 = 0.5;
/// degrees of opening checked
pub const RELIEF_OPENING: f64 = 12.0;
/// mm: less than this is not a conflict
pub const RELIEF_TOUCH: f64 = 0.02;
/// mm of splint the relief always leaves (where it was thinner: untouched)
pub const RELIEF_KEEP: f64 = 0.3;
/// mm: left thinner than this by the relief = warning
pub const RELIEF_THIN: f64 = 0.8;
/// mm: teeth this close under the splint are in their imprint
pub const RELIEF_SEATED: f64 = 0.3;
/// share of the underside in its imprint below which these are not its teeth
pub const RELIEF_SEATED_MIN: f64 = 0.1;
/// share of the underside inside the teeth above which they are not in place
pub const RELIEF_OVERLAP_MAX: f64 = 0.02;
/// relieved, relieved and thin
pub const RELIEF_COLOURS: [[f32; 4]; 2] = [[1.0, 0.55, 0.1, 0.85], [0.9, 0.1, 0.1, 0.9]];
/// mm: holes for the osteosynthesis wire, through the buccal flange
pub const SPLINT_WIRE_HOLE_DIAMETER: f64 = 1.5;
/// mm of material at least between a wire hole and the teeth (either arch)
pub const SPLINT_WIRE_HOLE_TEETH_GAP: f64 = 0.5;
/// mm of material at least between a wire hole and the splint's outer edge
pub const SPLINT_WIRE_HOLE_WALL: f64 = 0.5;
/// mm the hole cylinder sticks out above and below the splint
pub const SPLINT_WIRE_HOLE_OVERSHOOT: f64 = 1.0;
/// mm, default slab thickness
pub const SECTION_THICKNESS: f64 = 2.0;
/// mm
pub const SECTION_THICKNESS_MIN: f64 = 0.2;
/// mm
pub const SECTION_THICKNESS_MAX: f64 = 10.0;
/// mm, smallest square drawn for the plane
pub const SECTION_PLANE_SIZE: f64 = 140.0;
/// px, contour lines
pub const SECTION_LINE_WIDTH: f64 = 3.0;
/// mm between the rows that fill caps and measure overlap areas
pub const SECTION_FILL_STEP: f64 = 0.05;
/// mm²: smaller overlaps on the section are noise (row sampling)
pub const SECTION_OVERLAP_MIN_AREA: f64 = 0.05;
/// fraction of edges: up to this many open edges, a mesh is "nearly closed"
pub const ANALYSIS_MAX_OPEN_EDGES: f64 = 0.001;
/// mm: distance map red below this (and inside the target)
pub const DIST_RED: f64 = 1.0;
/// mm: yellow below this, green beyond (screw to root: target margin ~2 mm)
pub const DIST_YELLOW: f64 = 2.0;
/// mm: maximum letter height (letters fit between the two clicks)
pub const TEXT_HEIGHT: f64 = 3.0;
/// mm engraved into the part, or embossed above it
pub const TEXT_DEPTH: f64 = 0.5;
/// mm the cutter reaches past the surface, for a clean Boolean
pub const TEXT_OVERLAP: f64 = 0.3;
/// mm: smaller letters may not read once printed
pub const TEXT_MIN_HEIGHT: f64 = 2.0;
/// mm of material that must stay under an engraving
pub const PRINT_MIN_WALL: f64 = 0.5;
/// mm once printed, thickness map: red below. To start with; it depends on the resin, the surgeon has the last word
pub const THICK_MIN: f64 = 1.0;
/// mm between the places looked at, and what is only said to be thick
pub const THICK_STEP: f64 = 0.5;
pub const THICK_MOST: f64 = 12.0;
pub const THICK_RED: [f32; 4] = [0.88, 0.08, 0.10, 1.0];
/// mm from the highest cusp tip to the flat base (case1 by hand: lower 15.9, upper 34.4 with the palate)
pub const MODEL_HEIGHT: f64 = 20.0;
/// mm: the scan is cut at least this far above the base, so a wall always remains
pub const MODEL_MIN_WALL: f64 = 1.0;
/// mm of ragged border removed along the scan's open edge (never in the teeth zone)
pub const MODEL_FRINGE: f64 = 1.0;
/// mm under the neighbouring cusp tips that is never trimmed (crowns + marginal gingiva)
pub const MODEL_TEETH_BAND: f64 = 8.0;
/// mm, seen from above: how far to look for the neighbouring cusp tips
pub const MODEL_TEETH_RADIUS: f64 = 6.0;
/// mm: points at most this far below the highest one count as cusp tips (curve of Spee, tilt)
pub const MODEL_OCCLUSAL_SPREAD: f64 = 6.0;
/// smoothing passes of the base outline (moves only the base's own vertices)
pub const MODEL_OUTLINE_SMOOTH: usize = 30;
/// extra passes allowed until the outline no longer crosses itself
pub const MODEL_OUTLINE_SMOOTH_MAX: usize = 500;
/// vertices: a part hanging by one vertex and smaller than this is removed (a loose sliver)
pub const MODEL_PINCH_MAX: usize = 300;
/// detached pieces smaller than this share of the scan are removed
pub const MODEL_SCRAP_FRACTION: f64 = 0.01;
/// mm: with a full palate, the base goes this far under its deepest point (nothing of the palate is cut)
pub const MODEL_UNDER_PALATE: f64 = 3.0;
/// mm, the bar across a horseshoe's opening (stops it flexing; 4 was too thin, surgeon 2026-11-09)
pub const MODEL_BAR_DIAMETER: f64 = 8.0;
/// mm of palatal gingiva kept beyond the teeth zone (seen from above) when the palate is left out
pub const MODEL_PALATE_MARGIN: f64 = 3.0;
/// mm the bar's line starts inside the opening (beyond its radius)
pub const MODEL_BAR_INSET: f64 = 1.0;
/// mm: farther in than this, give up (the panel says there is no bar)
pub const MODEL_BAR_MAX_INSET: f64 = 20.0;
/// most face rings of fringe put back to keep a protected part attached
pub const MODEL_REATTACH_RINGS: usize = 30;
/// mm: gap between the bite fitted on the upper arch and on the lower arch
pub const BITE_TOLERANCE: f64 = 0.5;
/// deg: same, in rotation
pub const BITE_MAX_ANGLE: f64 = 1.5;
/// share of the bite within BITE_INLIER of the arches in the common fit (case1: 0.78)
pub const BITE_MIN_FIT: f64 = 0.6;
/// each arch must hold at least this share of the bite (else: not a bite of both)
pub const BITE_MIN_SHARE: f64 = 0.1;
/// mm: a bite point this close to an arch fits it
pub const BITE_INLIER: f64 = 0.3;
/// start points of the global search, spread over the arches
pub const BITE_SEARCH_SPOTS: usize = 60;
/// mm around a start point used for the arch's direction there
pub const BITE_NEIGHBOURHOOD: f64 = 8.0;
/// mm, models: the stem from a female to the lower model, flat on the base plane
pub const PIN_STEM_DIAMETER: f64 = 5.0;
/// mm the stem goes into the lower model past its surface
pub const PIN_STEM_SINK: f64 = 1.5;
/// s: an external tool (PrusaSlicer, UVtools) silent this long is stopped
pub const PRINT_TOOL_TIMEOUT: f64 = 300.0;
/// mm: pixel of the fast slicing that brings the supports back (8 x the printer's 18 um)
pub const PRINT_PREVIEW_PIXEL: f64 = 0.144;
/// 0 - 1: flat areas of the support preview are meshed with fewer faces
pub const PRINT_PREVIEW_ADAPTIVITY: f64 = 0.3;
/// s without moving before the supports of a part are regenerated
pub const PRINT_UPDATE_DELAY: f64 = 0.4;
/// mm between the pad and the lowest point of a supported part
pub const PRINT_SUPPORT_LIFT: f64 = 5.0;
/// %: PrusaSlicer's relative density of support points
pub const PRINT_SUPPORT_DENSITY: usize = 100;
/// mm: diameter of a support tip where it touches the part, TO TEST (print)
pub const PRINT_SUPPORT_TIP: f64 = 0.4;
/// mm a support tip goes into the part (PrusaSlicer's default)
pub const PRINT_SUPPORT_PENETRATION: f64 = 0.2;
/// a pad (raft) under the supports
pub const PRINT_SUPPORT_PAD: bool = true;
/// mm: faces of a part this close to the bone, teeth or scan it fits are bearing surfaces
pub const PRINT_BEARING_DISTANCE: f64 = 0.5;
/// supports recomputed when a part stops moving: off by default, it slows orienting (surgeon 2026-12-20)
pub const PRINT_LIVE_DEFAULT: bool = false;
/// mm each side of a bearing surface: the slab where no support may start
pub const PRINT_BLOCKER_HALF: f64 = 0.3;
/// mm2: an unsupported island smaller than this on one layer is a rasterisation sliver
pub const PRINT_ISLAND_MIN_AREA: f64 = 1.0;
/// an island group counts when its volume exceeds that area over this many layers
pub const PRINT_ISLAND_MIN_LAYERS: usize = 5;
/// mm left between parts (and to the plate's edge) by "Disposer"
pub const PRINT_PART_GAP: f64 = 3.0;
/// degrees: the quick tilt presets
pub const PRINT_TILTS: [f64; 4] = [0.0, 30.0, 45.0, 90.0];
/// mm: the raft, one rigid plate under every part, cured against the build plate
pub const PRINT_RAFT_THICKNESS: f64 = 1.2;
/// mm the raft extends past the parts and their supports
pub const PRINT_RAFT_MARGIN: f64 = 2.0;
/// mm: the raft's top edge overhangs its foot by this much (bevel: the scraper slides under)
pub const PRINT_RAFT_LIP: f64 = 1.0;
/// degrees: a part arrives bearing surface up and tilted (no flat face parallel to the plate)
pub const PRINT_TILT_DEFAULT: f64 = 30.0;
/// mm: the synthetic test piece's plate (asymmetric: one corner cut)
pub const PRINT_TEST_PLATE: [f64; 3] = [30.0, 20.0, 2.5];
/// %: the surface passes where the structure's probability has this value
pub const VOL_THRESHOLD: f64 = 50.0;
/// %, by default: maxilla, mandible, upper teeth, lower teeth, canal (surgeon, 2026-12-29)
pub const VOL_THRESHOLDS: [f64; 5] = [20.0, 43.0, 40.0, 40.0, VOL_THRESHOLD];
/// smoothing passes by default for the teeth (surgeon, 2026-12-29)
pub const VOL_SMOOTH_TEETH: usize = 10;
/// mm: two teeth are two when the narrowest place between them is this much thinner (half thickness) than the smaller one
pub const TOOTH_RISE: f64 = 0.5;
/// mm: the thickness is evened out over this before looking for the teeth
pub const TOOTH_BLUR: f64 = 0.3;
/// mm3: smaller than this is not a tooth
pub const TOOTH_LEAST: f64 = 20.0;
/// a molar's volume, in times the middle one of its arch (to propose the numbers)
pub const TOOTH_MOLAR: f64 = 1.35;
/// mm between two neighbours: more, and a tooth may be missing
pub const TOOTH_GAP: f64 = 2.5;
/// mm3: smaller loose pieces are hidden (same as DentalSegmentator in 3D Slicer)
pub const VOL_MIN_PIECE: f64 = 60.0;
/// smoothing passes by default for a label file (staircase surface); 0 for probabilities
pub const VOL_SMOOTH_LABELS: usize = 8;
/// strength of one smoothing pass
pub const VOL_SMOOTH_FACTOR: f64 = 0.5;
/// smoothing passes by default for the maxilla and the mandible (surgeon, 2026-12-11)
pub const VOL_SMOOTH_BONE: usize = 17;
/// HU: default threshold of "Trier par unités Hounsfield" (bone on a CT; CBCT is uncalibrated)
pub const VOL_HU_THRESHOLD: f64 = 400.0;
/// smoothing passes by default of that single solid (like the bone)
pub const VOL_HU_SMOOTH: usize = 17;
/// voxels: a click this close to a piece picks it
pub const VOL_PICK_RADIUS: usize = 4;
/// s without touching a setting before the surface is recomputed
pub const VOL_UPDATE_DELAY: f64 = 0.3;
/// mm kept around the mandible for that program (it looks 20 mm around it)
pub const VOL_FUSION_MARGIN: f64 = 25.0;
/// cm3 taken back from the skull before the skull's own surface is cut
pub const VOL_FUSION_TAKEN: f64 = 0.05;
/// s, the mandible redrawn from the CBCT (30-70 s on the M5 Pro)
pub const VOL_FUSION_TIMEOUT: usize = 900;
/// mm between two samples of the skin and airway by Hounsfield units
pub const TISSUE_STEP: f64 = 0.6;
/// mm: an opening narrower than twice this is plugged by the skin (nostril, lips, ear)
pub const TISSUE_PLUG: f64 = 5.0;
/// mm the skin still goes into such an opening
pub const TISSUE_FOLD: f64 = 2.5;
/// mm: half the thickness under which something is not the patient (chin rest)
pub const TISSUE_SHEET: f64 = 1.5;
/// mm: cracks of the skin narrower than twice this are closed over
pub const TISSUE_CRACK: f64 = 1.5;
/// mm: the pharynx stops where the air is narrower than twice this (nose, mouth), and this much further
pub const TISSUE_NECK: f64 = 2.5;
pub const TISSUE_REACH: f64 = 1.2;
/// mm: the widest airway cut by the bottom of the field of view
pub const TISSUE_FLOOR: f64 = 45.0;
/// mm: the pharynx is this close to the middle of the head
pub const TISSUE_MIDDLE: f64 = 18.0;
/// mm³: smaller pieces of air or skin are left out
pub const TISSUE_LEAST: f64 = 1000.0;
pub const TISSUE_SMOOTH_SKIN: usize = 10;
pub const TISSUE_SMOOTH_AIRWAY: usize = 4;
/// mm between the grid lines of the Le Fort I cut surface
pub const ORTHO_LEFORT_SPACING: f64 = 1.5;
/// mm the Le Fort I's posterior stop goes down from the cut plane (past the tuberosities)
pub const ORTHO_PTM_DROP: f64 = 40.0;
/// mm the Le Fort I surface starts in front of the clicked line (the nasal spine sticks out)
pub const ORTHO_MARGIN: f64 = 15.0;
/// mm, Le Fort I: wide laterally (the buttress / zygoma runs past the last point)
pub const ORTHO_END_EXTENSION_LEFORT: f64 = 30.0;
/// mm the BSSO's buccal vertical cut starts outside the bone (towards the surgeon)
pub const ORTHO_BSSO_OUTSIDE: f64 = 10.0;
/// mm: nerve canal vertices this close to the buccal cut's plane set its depth
pub const ORTHO_BSSO_NERVE_BAND: f64 = 3.0;
/// mm: the canal's width (its vertices this far beyond the nearest one belong to it)
pub const ORTHO_BSSO_CANAL: f64 = 4.0;
/// mm: depth of the buccal cut when neither teeth nor nerve canal are found there
pub const ORTHO_BSSO_DEFAULT_DEPTH: f64 = 6.0;
/// mm the buccal cut stops lateral to the teeth, in its own plane (surgeon; to be tested)
pub const ORTHO_BSSO_TEETH_DISTANCE: f64 = 2.0;
/// mm above and below the two blue points where the lower teeth are looked for
pub const ORTHO_BSSO_TEETH_HEIGHT: f64 = 10.0;
/// mm: the buccal cut never stops shallower than this past the blue points' line
pub const ORTHO_BSSO_MIN_DEPTH: f64 = 0.5;
/// mm the split runs past its last point (so it exits the lingual cortex)
pub const ORTHO_BSSO_EXIT: f64 = 6.0;
/// mm: the bone this close to each point of the split sets its height there
pub const ORTHO_BSSO_HEIGHT_RADIUS: f64 = 4.0;
/// mm the split reaches above and below the bone
pub const ORTHO_BSSO_HEIGHT_MARGIN: f64 = 5.0;
/// an orange point in this lower share of the blue cut's height, above the bone's lower border, is an exit point
pub const ORTHO_BSSO_LOWER_SHARE: f64 = 1.0 / 3.0;
/// mm along the split before it runs in the middle of the bone
pub const ORTHO_BSSO_LEAVE: f64 = 5.0;
/// share of the height, below the entry and above the exit, where the split joins the middle of the bone
pub const ORTHO_BSSO_JOIN: f64 = 0.25;
/// mm on each side of the split where the bone's two faces are looked for
pub const ORTHO_BSSO_THICKNESS_REACH: f64 = 15.0;
/// mm of bone left at least outside a split pushed out by the teeth
pub const ORTHO_BSSO_MIN_WALL: f64 = 1.0;
/// mm the split's end looks for its way out of the bone
pub const ORTHO_BSSO_EXIT_REACH: f64 = 20.0;
/// mm between samples of the split's path
pub const ORTHO_BSSO_SPACING: f64 = 1.5;
/// mm: thickness of the simulated saw cut
pub const ORTHO_KERF: f64 = 0.5;
/// samples per segment of the smooth line through the clicked points
pub const ORTHO_SMOOTH_STEPS: usize = 6;
/// mm3: smaller pieces left by the cut (chips) join the nearest large piece
pub const ORTHO_MIN_PIECE: f64 = 500.0;
/// green
pub const POINT_BALL_COLOUR: [f32; 4] = [0.15, 0.85, 0.3, 1.0];
/// orange: a landmark proposed by the AI, not yet re-placed by hand
pub const LANDMARK_AI_COLOUR: [f32; 4] = [1.0, 0.45, 0.0, 1.0];
/// mm: a ball is never smaller than this, whatever the point's own size
pub const POINT_BALL_MIN_RADIUS: f64 = 1.2;
pub const SPLINT_BALL_COLOUR: [f32; 4] = [0.0, 0.0, 0.85, 1.0];
pub const SPLINT_TUBE_COLOUR: [f32; 4] = [0.62, 0.58, 0.12, 1.0];
/// mm
pub const SPLINT_BALL_RADIUS: f64 = 1.2;
/// mm
pub const SPLINT_TUBE_RADIUS: f64 = 0.4;
/// mm between the tube's rings
pub const SPLINT_LIMIT_STEP: f64 = 0.4;
/// mm: the tube is smoothed over this length (gaps between the teeth, scan noise)
pub const SPLINT_LIMIT_SMOOTH: f64 = 0.6;
/// mm: a hit this far lingual of the straight line between two points is not the buccal side
pub const SPLINT_LIMIT_DEPTH: f64 = 6.0;
/// opacity of what is behind the teeth
pub const SPLINT_LIMIT_HIDDEN: f64 = 0.22;
/// yellow line, end points and label
pub const MEASURE_COLOUR: [f32; 4] = [1.0, 0.85, 0.1, 1.0];
/// px
pub const MEASURE_LINE_WIDTH: f64 = 2.5;
/// px, end points
pub const MEASURE_POINT_SIZE: f64 = 9.0;
/// px: shorter mouse travel = a click (then click the second point)
pub const MEASURE_DRAG_PX: usize = 6;
/// mm: a CBCT tooth vertex this close to the scan crowns is a crown vertex
pub const FUSE_SNAP_MAX: f64 = 1.0;
/// degrees between the tooth's and the scan's surface directions (else: other side)
pub const FUSE_MAX_ANGLE: f64 = 60.0;
/// mm: closest point this near the edge of the scan crown patch (gum line): not snapped
pub const FUSE_BORDER_GAP: f64 = 0.3;
/// mm: crown edges longer than this are split before snapping
pub const FUSE_MAX_EDGE: f64 = 0.25;
/// at most 2 halvings
pub const FUSE_SUBDIVIDE_PASSES: usize = 2;
/// rings: the scan crown selection's small holes are filled (grow then shrink)
pub const FUSE_CROWN_CLOSE: usize = 4;
/// mm: the reported deviation leaves out this band along the gum line
pub const FUSE_REPORT_MARGIN: f64 = 0.5;
/// rounds of reverse pull into the grooves the CBCT could not see
pub const FUSE_GROOVE_PASSES: usize = 6;
/// rounds evening out the crown triangles on the scan surface, after each pull
pub const FUSE_RELAX_PASSES: usize = 1;
/// mm: transition band below the crown; beyond it the roots never move
pub const FUSE_BLEND: f64 = 1.0;
/// False: crowns only projected onto the scan (previous method)
pub const FUSE_EXACT: bool = true;
/// mm: scan crown points this close to the fused crown (same side) can be transplanted
pub const FUSE_EXACT_TOL: f64 = 0.15;
/// mm from the gum line: below it the projected CBCT crown stays, joining the root. Tried in order until the seam closes (the add-on: the first only).
pub const FUSE_EXACT_MARGINS: [f64; 5] = [0.5, 0.75, 1.0, 1.4, 1.8];
/// mm: clearance around the transplanted triangles, closed by the seam
pub const FUSE_EXACT_GAP: f64 = 0.1;
/// triangles: smaller transplanted pieces (or teeth crumbs left in a hole) dropped
pub const FUSE_EXACT_MIN_FACES: usize = 200;
/// mm: a scan zone border and a teeth hole border this close (on average) are joined
pub const FUSE_EXACT_PAIR: f64 = 1.0;
/// vertices: a smaller leftover hole (either side) is closed by a fan of triangles
pub const FUSE_EXACT_SMALL_HOLE: usize = 60;
/// rounds leaving out the zone pieces whose border can't be joined to the teeth
pub const FUSE_EXACT_RETRIES: usize = 12;
/// mm: scan points this close to the CBCT teeth (same side) are crown, added to the "Crowns" selection
pub const FUSE_CROWN_REACH: f64 = 0.5;
/// mm: a teeth vertex this close to the Le Fort segment is in the maxilla (roots)
pub const LEFORT_TEETH_REACH: f64 = 2.0;
/// teeth with at least this share of vertices in the segment move with it
pub const LEFORT_TEETH_SHARE: f64 = 0.15;
/// cyan: occlusal plane drawn in the view
pub const OCCLUSAL_PLANE_COLOUR: [f32; 4] = [0.2, 0.85, 0.95, 1.0];
pub const HINGE_MIN: f64 = -15.0;
pub const HINGE_MAX: f64 = 30.0;
/// mm drawn past each condyle
pub const HINGE_AXIS_PAST: f64 = 15.0;
/// orange
pub const HINGE_AXIS_COLOUR: [f32; 4] = [1.0, 0.6, 0.1, 1.0];
/// degrees between the trials of "Fermer au premier contact"
pub const INTERMEDIATE_STEP: f64 = 0.5;
/// mm of overlap counted as a contact
pub const INTERMEDIATE_TOUCH: f64 = 0.05;
/// impression vertices looked up on the CBCT teeth
pub const INTERMEDIATE_FIT_SAMPLES: usize = 2000;
/// mm: this close = on the teeth
pub const INTERMEDIATE_FIT_REACH: f64 = 1.0;
/// share on the teeth below which the impression is not registered
pub const INTERMEDIATE_FIT_MIN: f64 = 0.1;
/// upper, lower arch
pub const INTERMEDIATE_COLOURS: [[f32; 4]; 2] = [[0.95, 0.9, 0.75, 1.0], [0.7, 0.85, 0.95, 1.0]];
pub const INTERMEDIATE_GHOST_COLOUR: [f32; 4] = [0.75, 0.75, 0.75, 0.25];
/// mm searched either side of the midline for the contact between the centrals
pub const SEG_MIDLINE_SEARCH: f64 = 2.0;
/// mm: cell of the height map in which the row of teeth is read
pub const ROW_CELL: f64 = 0.2;
/// mm below the highest cusps still looked at for the edges and cusps (tilt, curve of Spee, worn teeth)
pub const ROW_SPREAD: f64 = 7.0;
/// share of the arch's depth, from its back, where its inside is looked at from
pub const ROW_INSIDE: f64 = 0.25;
/// mm: depth of an edge or a cusp tip
pub const ROW_TIP: f64 = 1.5;
/// mm: edges and cusps farther than this from their common plane do not decide it
pub const ROW_LEVEL: f64 = 2.5;
/// mm: smoothing of the line through the edges and cusps
pub const ROW_SMOOTH: f64 = 3.0;
/// mm: a row shorter than this is not an arch
pub const ROW_SHORTEST: f64 = 40.0;
/// mm: height of the crowns read below the edges and cusps, and half width of the row
pub const ROW_BAND: f64 = 4.0;
pub const ROW_CROSS: f64 = 6.0;
/// mm²: a contact is a dip at least this deep in the section of the crowns; less between thin teeth
pub const ROW_DIP: f64 = 2.0;
pub const ROW_DIP_THIN: f64 = 0.4;
/// mm²: section of the crowns under which teeth are thin (incisors)
pub const ROW_THIN: f64 = 14.0;
/// mm: a last tooth is at least this wide; and, unless as wide as a molar, it has cusps: the gum behind is smooth
pub const ROW_LAST_TOOTH: f64 = 7.5;
pub const ROW_WIDE_TOOTH: f64 = 11.0;
pub const ROW_RELIEF: f64 = 0.45;
/// mm: the contact this close to the axis of symmetry is the midline
pub const ROW_MIDLINE: f64 = 4.0;
/// fewer contacts than this: the row was not read
pub const ROW_MIN_CONTACTS: usize = 4;
/// mm along the arch from the midline to behind the canine: 15 to 30, else it is another contact
pub const ROW_CANINE: std::ops::Range<f64> = 15.0..30.0;
/// mm between the arch curve's stations
pub const SEG_STEP: f64 = 0.25;
/// mm: half thickness of the slab across the arch read at each station
pub const SEG_SLAB: f64 = 0.5;
/// mm: half width of the crowns read across the arch
pub const SEG_CROSS: f64 = 7.0;
/// crown points a 2-degree bin needs to place the arch curve (fewer: skipped)
pub const SEG_MIN_BIN_POINTS: usize = 8;
/// mm: no contact closer than this to the ends of the arch curve (it ends mid last tooth)
pub const SEG_END_MARGIN: f64 = 3.0;
/// mm either side of the midline: the central incisors' palatal end, the bend of the U
pub const SEG_MIDLINE_BAND: f64 = 2.5;
/// mm: the midline cut stops this far behind the central incisors
pub const SEG_STOP_BEHIND: f64 = 1.5;
/// mm: a cut starts this far outside the arch (buccal side)
pub const SEG_REACH_OUT: f64 = 6.0;
/// mm between the points of a line laid on the surface
pub const SEG_DRAPE_STEP: f64 = 0.3;
/// mm either side over which the arch's direction is taken
pub const SEG_TANGENT_SPAN: f64 = 2.0;
/// mm: the cut crosses the arch to this far inside the crowns' middle, then turns to the midline
pub const SEG_REACH_IN: f64 = 6.0;
/// degrees: a surface point facing within this of the arch's direction is a proximal wall
pub const SEG_WALL_ANGLE: f64 = 45.0;
/// mm beyond the gum line where the CBCT root trunks still count
pub const SEG_ROOT_DEPTH: f64 = 3.0;
/// mm: bony segments: grid of the cutters that follow the set-up's cut sheets
pub const BONY_GRID_STEP: f64 = 1.0;
/// mm a seated segment may enter its neighbours (teeth cut at their contact slide on each other; surgeon 2026-12-20: 0.75 mm into the canine)
pub const SEG_NEIGHBOUR_OVERLAP: f64 = 0.1;
/// mm: the points of a segment and its neighbour this close are checked against each other
pub const SEG_NEIGHBOUR_REACH: f64 = 3.0;
pub const SEG_NEIGHBOUR_POINTS: usize = 4000;
/// at most this many pushes out of the neighbours before seating
pub const SEG_CLEAR_STEPS: usize = 20;
/// with neighbours, the finishing seating is started again while it still moves
pub const SEG_RESEAT_ROUNDS: usize = 3;
/// mm: below this, it no longer moves    # at most this many of each side
pub const SEG_RESEAT_STILL: f64 = 0.01;
/// mm either side over which the contact signal is averaged
pub const SEG_SMOOTH: f64 = 0.5;
/// contact signal (in spreads above its mean) a peak must reach to be a candidate cut
pub const SEG_PEAK: f64 = 0.8;
/// mm: two candidate cuts are never closer (the narrowest tooth is wider)
pub const SEG_MIN_GAP: f64 = 4.0;
/// a tooth axis tilted more than ~53 degrees from the occlusal axis is not trusted (vertical used)
pub const SEG_AXIS_MIN_COS: f64 = 0.6;
/// mm from the crown's middle towards the apices where the gap between two roots is read
pub const SEG_ROOT_LEVELS: [f64; 2] = [5.0, 15.0];
/// mm between those levels
pub const SEG_ROOT_STEP: f64 = 1.5;
/// mm either side of the roots' middle (bucco-palatal) read at each level
pub const SEG_ROOT_ACROSS: f64 = 3.0;
/// mm either side of the cut where root points count
pub const SEG_ROOT_REACH: f64 = 8.0;
/// mm: dashes of a candidate cut
pub const SEG_DASH: f64 = 0.8;
/// px: a candidate cut this close to the mouse is highlighted
pub const SEG_HOVER_PX: usize = 10;
/// black, dashed
pub const SEG_CANDIDATE_COLOUR: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// bright yellow
pub const SEG_HOVER_COLOUR: [f32; 4] = [1.0, 0.92, 0.2, 1.0];
/// orange
pub const SEG_CHOSEN_COLOUR: [f32; 4] = [1.0, 0.45, 0.05, 1.0];
/// dark red: the palatal midline cut, always there
pub const SEG_MIDLINE_COLOUR: [f32; 4] = [0.6, 0.05, 0.05, 1.0];
/// segment tints
pub const SEG_COLOURS: [[f32; 4]; 7] = [[0.35, 0.65, 1.0, 0.28], [1.0, 0.55, 0.25, 0.28], [0.4, 0.9, 0.45, 0.28], [0.85, 0.4, 0.9, 0.28], [1.0, 0.9, 0.3, 0.28], [0.3, 0.9, 0.9, 0.28], [1.0, 0.4, 0.5, 0.28]];
/// opacity of the lower arch while the cuts are chosen (1 = opaque)
pub const SEG_LOWER_ALPHA: f64 = 0.25;
/// %: angulation hold of a segment (the anterior one, with the incisors: 100 %)
pub const SEG_HOLD_DEFAULT: f64 = 70.0;
/// mm² per rad²: rotational spring at 50 % (at h %: x h / (100 - h)); patient: 70 % -> 0.8 degrees
pub const SEG_HOLD_STIFFNESS: f64 = 500.0;
/// share of the guidance given to the contact-curve springs ("Selon la courbe")
pub const SEG_CURVE_SHARE: f64 = 0.5;
// --- A printed model in segments (the values of the mini OMFS Planner)
/// mm under the neighbouring cusp tips read as crowns.
pub const SEG_CROWN_BAND: f64 = 6.0;
/// mm either side over which a cut's own direction is taken: about one tooth, so it stays square to the arch.
pub const SEG_DIRECTION_SPAN: f64 = 7.0;
/// mm either side of a contact where the lowest point between the two teeth is looked for.
pub const SEG_REFINE: f64 = 1.5;
/// mm: farther than this from the arch, the mouse shows no free cut.
pub const SEG_MANUAL_REACH: f64 = 12.0;
/// mm: a free cut is never closer than this to a chosen one; a proposed one this close to it is hidden.
pub const SEG_MANUAL_GAP: f64 = 2.0;
/// mm: dashes of the arch line, and of the midline where there is no palate.
pub const SEG_GUIDE_DASH: f64 = 1.2;
pub const SEG_ARCH_COLOUR: [f32; 4] = [0.1, 0.35, 0.9, 0.9];
/// mm: how far the cutting solid reaches outside the arch, to the side, and past the model's height.
pub const SEG_CUTTER_OUT: f64 = 40.0;
pub const SEG_CUTTER_SIDE: f64 = 120.0;
pub const SEG_CUTTER_OVER: f64 = 10.0;
/// mm: past the midline, where the other side is already cut: two cuts on the same plane would leave a fin.
pub const SEG_CUTTER_LAP: f64 = 0.01;
/// mm³: smaller crumbs left by a cut are removed.
pub const SEG_CRUMB_VOLUME: f64 = 1.0;
/// mm: an arch scan whose largest side is outside this range is probably not in mm.
pub const SCAN_SIZE: [f64; 2] = [25.0, 200.0];
/// s, reading a DICOM series
pub const DICOM_TIMEOUT: usize = 600;
/// Nouveau cas: 'PRECISE' (~20-30 min, as the Segmentator app) or 'FAST' (~3-5 min)
pub const CASE_SEGMENTATION_MODE: &str = "PRECISE";
/// s between two looks at the background segmentation
pub const CASE_POLL_INTERVAL: f64 = 1.0;
/// ALI-CBCT: "mps" (GPU, ~3 min on the M5 Pro) or "cpu" (~5 min); same landmarks
pub const AI_LANDMARKS_DEVICE: &str = "mps";
/// mm per slice pixel; 0 = the volume's smallest voxel spacing (no detail lost)
pub const SLICE_PIXEL: f64 = 0.0;
/// view distance of a slice view, as a share of the volume's largest extent
pub const SLICE_FIT: f64 = 0.9;
/// share of the 3D viewport's width given to the column of three slice views (left)
pub const SLICE_COLUMN_FACTOR: f64 = 0.3;
/// a saved file's slice views found again by their rectangle (share of the window)
pub const SLICE_RECT_TOLERANCE: f64 = 0.02;
/// a landmark closer than this to a slice is drawn on it (dot + name)
pub const SLICE_LANDMARK_MM: f64 = 1.5;
/// px, the dot of a landmark on a slice
pub const SLICE_LANDMARK_RADIUS: f64 = 5.0;
/// mouse pixels per slice, left + right buttons held
pub const SLICE_SCROLL_PIXELS: usize = 4;
/// trackpad pixels per slice (two-finger swipe)
pub const SLICE_TRACKPAD_PIXELS: usize = 6;
/// px before a left drag moves the crosshair (left then right = scroll, not a move)
pub const SLICE_DRAG_THRESHOLD: usize = 4;
/// window / level change per mouse pixel, in thousandths of the automatic window
pub const SLICE_WL_SPEED: f64 = 2.0;
/// Ctrl + wheel
pub const SLICE_ZOOM_STEP: f64 = 1.15;
/// px, mesh contours on the slices
pub const SLICE_CONTOUR_WIDTH: f64 = 2.0;
/// automatic window: these gray value percentiles become black and white
pub const SLICE_WINDOW_PERCENTILES: [f64; 2] = [1.0, 99.5];
pub const SLICE_PRESETS: &[(&str, f64, f64)] = &[("Os", 2000.0, 400.0), ("Tissus mous", 400.0, 40.0)];
/// a segment whose landmarks are not placed
pub const SOFT_DEFAULT_RATIO: f64 = 0.8;
/// skin up to this far from the moved bone follows it fully (x ratio)
pub const SOFT_FULL_MM: f64 = 18.0;
/// ... and not at all from this far
pub const SOFT_ZERO_MM: f64 = 35.0;
/// where the fixed bone is about as close: half and half over this band
pub const SOFT_BLEND_MM: f64 = 4.0;
/// smoothing of the weights over the skin mesh (no tears between regions)
pub const SOFT_SMOOTH_STEPS: usize = 12;
/// pre-op skin ghost: light blue, see-through
pub const SOFT_PREOP_COLOUR: [f32; 4] = [0.55, 0.75, 1.0, 0.35];
/// unsaved work copied aside this often, against a crash
pub const SAFETY_COPY_EVERY_S: u64 = 120;
/// « Actualiser »: how many steps can still be undone afterwards
pub const STEPS_HANDED_OVER: usize = 50;
/// s: a new version that shows nothing by then is given up
pub const REFRESH_LIMIT_S: u64 = 60;
/// s without touching anything before the window refreshes by itself, when that is asked for
pub const REFRESH_IDLE_S: u64 = 3;
/// height above the line where the two objects are blended
pub const SWAP_TRANSITION: f64 = 3.0;
/// 0 to 1: how much the donor's base takes the section of the receiver
pub const SWAP_NECK: f64 = 1.0;
/// 0 to 1: how much the donor takes the overall shape of the part it replaces
pub const SWAP_SHAPE: f64 = 0.0;
/// factor on the smoothing of the seam
pub const SWAP_SOFTNESS: f64 = 1.0;
/// fineness of the new part
pub const SWAP_CELL: f64 = 0.08;
/// size of the donor beside the receiver, as a part of the receiver's
pub const SWAP_BESIDE: f64 = 0.5;
/// steps of the fine alignment: mm, degrees, per cent
pub const SWAP_STEP_MM: f64 = 0.5;
pub const SWAP_STEP_DEG: f64 = 5.0;
pub const SWAP_STEP_SIZE: f64 = 5.0;
/// the copy being placed: blue; the result: ivory
pub const SWAP_COPY_COLOR: [f32; 4] = [0.35, 0.6, 0.95, 1.0];
pub const SWAP_COLOR: [f32; 4] = [0.93, 0.88, 0.76, 1.0];
/// the part of the donor kept, the part of the receiver replaced
pub const SWAP_KEEP_COLOR: [f32; 4] = [0.25, 0.8, 0.35, 1.0];
pub const SWAP_LIMIT_COLOR: [f32; 4] = [0.9, 0.22, 0.18, 1.0];
