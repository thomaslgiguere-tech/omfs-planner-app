//! What an AI assistant can do in the window, once the user has turned the local server on.
use crate::tools::Tool;
use crate::app::{App, Section};
use crate::camera::{Axis, Camera};
use eframe::egui::{self, Event, Pos2, vec2};
use plan::commands;
use plan::json::{Data, Json};
use services::mcp::{Answer, Call, Server, start};
use std::sync::mpsc::{Receiver, Sender, channel};

const PORT: u16 = 8737;

/// To paste once in a terminal. For every folder, and again without complaint: what was there before is replaced.
pub fn command(port: u16, key: &str) -> String {
    let quiet = if cfg!(windows) { "2>$null | Out-Null" } else { ">/dev/null 2>&1" }; // PowerShell, or the Mac's Terminal
    format!("claude mcp remove --scope user omfs-planner {quiet}; claude mcp add --scope user --transport http omfs-planner http://127.0.0.1:{port}/mcp --header \"Authorization: Bearer {key}\"")
}
/// To paste in a conversation already open: its tools are fixed, it goes through the terminal. No key in it.
pub fn message() -> String {
    let me = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    // Git Bash and both PowerShells take the escaped quotes; PowerShell also needs a word in front, and one behind to wait for the answer.
    let (quote, shell) = if cfg!(windows) { ("\\\"", "Dans PowerShell, mets « & » devant chaque ligne et « | Out-String » à la fin ; dans Git Bash, prends-les telles quelles.\n\n") } else { ("\"", "") };
    let (view, order) = ([r#"{"what":"window"}"#, r#"{"name":"…","args":{…}}"#]).map(|t| t.replace('"', quote)).into();
    format!("Branche-toi à la fenêtre OMFS Planner ouverte sur cet ordinateur. Si tu as déjà des outils « omfs-planner » qui répondent, sers-t'en. Sinon, passe par le terminal :\n\n\
\"{me}\" --demande\n    (la liste des outils et des commandes)\n\
\"{me}\" --demande state\n    (l'état du cas)\n\
\"{me}\" --demande view '{view}'\n    (une image de la fenêtre : la réponse est le chemin du fichier à lire)\n\
\"{me}\" --demande command '{order}'\n    (une commande, qui s'annule avec : --demande undo)\n\n{shell}\
Commence par regarder l'état et la fenêtre, puis dis-moi ce que tu vois. Ne change rien avant que je te le demande.")
}

/// Behind another window, the system stops asking for frames: an assistant still needs them, but only while it waits
/// for something. Asking is itself a frame: at each one, it would never stop.
fn awake(ctx: &egui::Context) { ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden); }

type Reply = Sender<Result<Answer, String>>;
pub struct Remote {
    pub server: Option<Server>,
    calls: (Sender<Call>, Receiver<Call>),
    /// Waiting for a calculation, or for the picture of the window.
    waiting: Option<Reply>,
    picture: Option<(Reply, u32)>,
    /// Mouse and keyboard events to play, one per frame: only when the application is started for a test.
    pub gestures: bool,
    script: std::collections::VecDeque<Vec<Event>>,
    played: Option<Reply>,
    pub calls_seen: usize,
    /// Every text in the window and its middle, for the scripted tests to press buttons by name.
    words: Vec<(String, Pos2)>,
}
impl Default for Remote { fn default() -> Self { Self { server: None, calls: channel(), waiting: None, picture: None, gestures: false, script: Default::default(), played: None, calls_seen: 0, words: vec![] } } }

fn tool(name: &str, what: &str, props: &[(&str, &str, &str)]) -> Json {
    let p = props.iter().map(|(n, t, d)| (n.to_string(), if t.is_empty() { Json::obj([("description", Json::str(*d))]) } else { Json::obj([("type", Json::str(*t)), ("description", Json::str(*d))]) })).collect();
    Json::obj([("name", Json::str(name)), ("description", Json::str(what)), ("inputSchema", Json::obj([("type", Json::str("object")), ("properties", Json::Obj(p))]))])
}

fn tools(gestures: bool) -> Json {
    let list = commands::ALL.iter().map(|c| format!("{} : {}{}", c.name, c.label, if c.args.is_empty() { String::new() } else { format!(" ({})", c.args) })).collect::<Vec<_>>().join("\n");
    let mut l = vec![
        tool("state", "L'état du cas : objets, repères, réglages, mouvements, mesures. Ni surfaces, ni images.", &[]),
        tool("command", &format!("Exécute une commande annulable, la même que le bouton de l'application. Commandes :\n{list}"), &[("name", "string", "nom de la commande"), ("args", "object", "ses arguments")]),
        tool("undo", "Annule la dernière étape (redo : la refait).", &[("redo", "boolean", "")]),
        tool("view", "Une image de la fenêtre (what = window) ou de la vue 3D seule (what = 3d).", &[("what", "string", "window ou 3d")]),
        tool("look", "Change ce que l'on regarde : panneau, objet actif, vue. Ne change pas le cas.", &[("panel", "string", "panneau à ouvrir"), ("close", "boolean", "fermer les autres panneaux"), ("select", "", "objet actif, nom ou numéro"), ("view", "string", "front, back, left, right, top, bottom"), ("center", "array", "point [x,y,z] au centre"), ("distance", "number", "distance de l'œil, mm"), ("frame", "boolean", "tout cadrer"), ("cursor", "array", "point des coupes"), ("slices", "boolean", "vues de coupe"), ("radiographs", "boolean", "radiographies dans la vue 3D"), ("section", "object", "plan de coupe : on, plane, offset, thickness, slab_only…"), ("tool", "string", "none, measure, pair, crowns : outil de souris")]),
        tool("open", "Importe ou ouvre des fichiers de cet ordinateur.", &[("paths", "array", "chemins complets")]),
        tool("save", "Enregistre le cas.", &[("path", "string", "chemin .omfs")]),
        tool("export", "Écrit un objet en STL, à sa place dans le patient.", &[("object", "", "nom ou numéro"), ("path", "string", "chemin .stl")]),
    ];
    if gestures { l.push(tool("words", "Essais : les textes visibles et leur place.", &[])); l.push(tool("gesture", "Essais : joue des gestes de souris et de clavier dans la fenêtre.", &[("events", "array", "[{move:[x,y]},{down:left},{up:left},{click:[x,y]},{drag:[x,y,x2,y2]},{key:G},{text:5},{wheel:[x,y]},{drop:chemin}]")])); }
    Json::Arr(l)
}

impl App {
    pub fn serve(&mut self, port: u16, key: Option<String>) {
        let (tx, ctx) = (self.remote.calls.0.clone(), self.ctx.clone());
        match start(port, key, tools(self.remote.gestures), move |c| { let _ = tx.send(c); awake(&ctx); }) {
            Ok(s) => { if let Err(e) = services::mcp::publish(&s) { self.warn(format!("Clé non enregistrée : {e}")); } self.remote.server = Some(s) }
            Err(e) => self.warn(e),
        }
    }

    /// Turned on by hand: the same door as last time, for those who know it, or another when a window of ours holds it.
    pub fn connect(&mut self) {
        let (last, key) = services::mcp::known().map_or((PORT, None), |k| (k.0, Some(k.1)));
        let free = std::iter::once(last).chain(PORT..PORT + 10).find(|p| std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok()).unwrap_or(PORT);
        self.serve(free, key);
    }

    pub fn answer_calls(&mut self) {
        let r = &self.remote;
        if r.waiting.is_some() || r.picture.is_some() || r.played.is_some() || !r.script.is_empty() { awake(&self.ctx); }
        if self.job.is_none() && let Some(r) = self.remote.waiting.take() {
            let n = self.notes.last().map(|n| (n.text.clone(), n.bad)).unwrap_or_default();
            let _ = r.send(if n.1 { Err(n.0) } else { Ok(Answer::Text(n.0)) });
        }
        if let Some((reply, wait)) = &mut self.remote.picture {
            if *wait > 0 { *wait -= 1; } else {
                let reply = reply.clone();
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |i| {
                    let raw: Vec<u8> = i.pixels().iter().flat_map(|p| p.to_array()).collect();
                    let _ = reply.send(Ok(Answer::Image(crate::gpu::png(i.resolution().map(|s| s as u32), &raw))));
                })));
                self.remote.picture = None;
            }
            self.ctx.request_repaint();
        }
        if self.remote.script.is_empty() && let Some(r) = self.remote.played.take() { let _ = r.send(Ok(Answer::Text("Joué".into()))); }
        if self.remote.waiting.is_some() || self.remote.picture.is_some() || self.remote.played.is_some() { return; }
        let Ok(c) = self.remote.calls.1.try_recv() else { return };
        self.remote.calls_seen += 1;
        awake(&self.ctx);
        let reply = c.reply.clone();
        match self.call(c) { Ok(Some(t)) => { let _ = reply.send(Ok(Answer::Text(t))); } Ok(None) => {} Err(e) => { let _ = reply.send(Err(e)); } }
    }

    fn call(&mut self, c: Call) -> Result<Option<String>, String> {
        let a = &c.args;
        match c.tool.as_str() {
            "state" => { let mut j = commands::state(self.case()); if let Json::Obj(l) = &mut j { l.push(("active_object".into(), self.object().map_or(Json::Null, |o| o.name.save()))); l.push(("panel".into(), Json::Str(format!("{:?}", self.active)))); l.push(("graphics".into(), { let i = self.state.adapter.get_info(); Json::Str(format!("{} ; {:?} ; {} {}", i.name, i.backend, i.driver, i.driver_info)) })); l.push(("fps_cpu_ms".into(), Json::Num(self.ctx.input(|i| i.unstable_dt as f64 * 1000.0)))); l.push(("notes".into(), Json::Arr(self.notes.iter().map(|n| n.text.save()).collect()))); } return Ok(Some(j.write())); }
            "command" => {
                let (label, act) = commands::action(a.get("name").text().unwrap_or(""), match a.get("args") { Json::Null => Json::Obj(vec![]), j => j.clone() })?;
                if self.job.is_some() { return Err("Un calcul est en cours".into()); }
                self.notes.clear();
                self.run(label, act);
                self.remote.waiting = Some(c.reply);
            }
            "print" => { let to = a.get("path").text().ok_or("path manque")?; crate::print::export(self, to.into())?; return Ok(Some("Export lancé".into())); }
            "snapshot" => self.snapshot_to(a.get("path").text().ok_or("path manque")?.into()),
            "undo" => { self.undo(*a.get("redo") == Json::Bool(true)); return Ok(Some(self.notes.last().map_or("Rien à annuler".into(), |n| n.text.clone()))); }
            "view" => {
                if a.get("what").text() == Some("3d") { let _ = c.reply.send(Ok(Answer::Image(self.picture_3d([1400, 1000])))); return Ok(None); }
                self.remote.picture = Some((c.reply, 4)); // let the panels settle first
            }
            "look" => self.look_at(a)?.map_or((), |_| ()),
            "open" => {
                let f: Vec<std::path::PathBuf> = a.get("paths").list().iter().filter_map(|p| p.text().map(Into::into)).collect();
                if f.is_empty() { return Err("paths : liste de chemins".into()); }
                self.notes.clear();
                self.take_files(f);
                self.remote.waiting = Some(c.reply);
            }
            "save" => { let p = a.get("path").text().map(Into::into).or(self.path.clone()).ok_or("path attendu")?; self.notes.clear(); self.save_to(p); self.remote.waiting = Some(c.reply); }
            "export" => {
                let id = commands::Args(a.clone()).object(self.case(), "object")?;
                std::fs::write(a.get("path").text().ok_or("path attendu")?, plan::parts::stl(self.case().get(id).unwrap())).map_err(|e| e.to_string())?;
                return Ok(Some("Écrit".into()));
            }
            "words" if self.remote.gestures => { let _ = c.reply.send(Ok(Answer::Text(Json::Arr(self.remote.words.iter().map(|(t, p)| Json::Arr(vec![Json::str(t.as_str()), Json::Num(p.x as f64), Json::Num(p.y as f64)])).collect()).write()))); }
            "gesture" if self.remote.gestures => { self.script(a.get("events").list())?; self.remote.played = Some(c.reply); }
            t => return Err(format!("Outil inconnu : {t}")),
        }
        Ok(if matches!(c.tool.as_str(), "look") { Some("Fait".into()) } else { None })
    }

    fn look_at(&mut self, a: &Json) -> Result<Option<()>, String> {
        if let Some(n) = a.get("panel").text() {
            let s = Section::ALL.iter().find(|s| format!("{s:?}").eq_ignore_ascii_case(n)).ok_or_else(|| format!("Panneaux : {:?}", Section::ALL))?;
            if *a.get("close") == Json::Bool(true) { self.open.clear(); }
            self.open.insert(*s);
            self.enter(*s);
            self.ui.scroll_to = Some(*s);
        }
        if let Json::Bool(b) = a.get("plate") { if *b { crate::print::open(self); } else { crate::print::close(self); } }
        if *a.get("select") != Json::Null { self.selected = Some(commands::Args(a.clone()).object(self.case(), "select")?); }
        if let Json::Bool(b) = a.get("slices") { self.show.slices = *b; }
        if let Json::Bool(b) = a.get("radiographs") { self.show.planes_3d = [*b; 3]; }
        match a.get("tool").text() {
            Some("none") => { self.stop_brush(); self.tool = Tool::None; }
            Some("pair") => { self.stop_brush(); self.tool = Tool::Pair(self.selected.ok_or("choisissez l'empreinte (select)")?); }
            Some("measure") => { self.stop_brush(); self.tool = Tool::Measure(None); }
            Some("crowns") => { let id = self.selected.ok_or("choisissez l'empreinte (select)")?; self.paint(id, crate::app::Paint::Crowns); }
            Some("zone") => { let id = plan::guide::source(self.case()).ok_or("choisissez l'os")?; if !self.painting(id, crate::app::Paint::Guide) { self.paint(id, crate::app::Paint::Guide); } }
            Some("area") => { let id = self.selected.ok_or("choisissez la pièce (select)")?; if !self.painting(id, crate::app::Paint::Area) { self.paint(id, crate::app::Paint::Area); } }
            Some(b @ ("smooth" | "inflate" | "mask" | "flatten" | "clay" | "grab")) => { use kernel::sculpt::Brush::*; let b = match b { "smooth" => Smooth, "inflate" => Inflate, "mask" => Mask, "flatten" => Flatten, "clay" => Clay, _ => Grab }; if self.brush != Some(b) { self.take_brush(b); } }
            Some("screw") => { self.stop_brush(); self.tool = Tool::Screw(None); }
            Some("outline") => { self.stop_brush(); self.tool = Tool::Outline; }
            Some("sleeve") => { self.stop_brush(); self.tool = Tool::Sleeve; }
            Some("fixation") => { self.stop_brush(); self.tool = Tool::Fixation; }
            Some("irrigation") => { self.stop_brush(); self.tool = Tool::Irrigation(None); }
            Some("trim") => { self.stop_brush(); self.tool = Tool::Trim; }
            Some("bar") => { self.stop_brush(); self.tool = Tool::Bar(None); }
            Some("female") => { self.stop_brush(); self.tool = Tool::Female(None); }
            Some("arm") => { self.stop_brush(); self.tool = Tool::Arm(self.active == crate::app::Section::Model); }
            Some("with") => { self.stop_brush(); self.tool = Tool::With; }
            Some(k @ ("cylinder" | "block" | "ball")) => { use plan::studio::Shaped::*; self.stop_brush(); self.tool = Tool::Form(match k { "cylinder" => Cylinder, "block" => Block, _ => Ball }); }
            Some("strap") => { self.stop_brush(); self.tool = Tool::Strap(None); }
            Some("mirror") => { self.stop_brush(); self.tool = Tool::Mirror(self.selected.ok_or("choisissez l'objet (select)")?, vec![]); }
            Some("wrap") => { self.stop_brush(); self.tool = Tool::Wrap(self.selected.ok_or("choisissez l'objet (select)")?); }
            Some("saw") => { let id = plan::model::scan(self.case()).ok_or("aucun scan")?; if self.tool != Tool::Saw(id) { crate::pieces::take(self, id); } }
            Some("match") => { self.stop_brush(); self.tool = Tool::Match; }
            Some(k @ ("keep_line" | "stop_line")) => { self.stop_brush(); self.tool = Tool::Divide(k == "keep_line"); }
            Some("rest") => { self.stop_brush(); self.tool = Tool::Rest; }
            _ => {}
        }
        match a.get("pick").text() { Some("lasso") => self.ui.more.shop.pick = crate::workshop::Pick::Lasso, Some("face") => self.ui.more.shop.pick = crate::workshop::Pick::Facet, Some(_) => self.ui.more.shop.pick = Default::default(), None => {} }
        if let Ok(p) = kernel::glam::Vec3::load(a.get("cursor")) { self.set_cursor(p); }
        if let Json::Obj(l) = a.get("section") {
            let Json::Obj(mut now) = self.ui.section.save() else { unreachable!() };
            for (k, v) in l { if let Some(x) = now.iter_mut().find(|x| x.0 == *k) { x.1 = v.clone(); } }
            self.ui.section = Data::load(&Json::Obj(now))?;
        }
        self.anim = None;
        if let Some(v) = a.get("view").text() {
            let x = match v { "front" => Axis::Front, "back" => Axis::Back, "left" => Axis::Right, "right" => Axis::Left, "top" => Axis::Top, "bottom" => Axis::Bottom, _ => return Err("view inconnue".into()) };
            self.cam = self.facing(self.cam, x);
        }
        if *a.get("frame") == Json::Bool(true) { self.cam = self.cam.framed(self.bounds(), self.view_size()); }
        if let Ok(p) = kernel::glam::Vec3::load(a.get("center")) { self.cam = Camera { center: p, ..self.cam }; }
        if let Some(d) = a.get("distance").num() { self.cam.dist = d as f32; }
        self.redraw();
        Ok(Some(()))
    }

    fn script(&mut self, l: &[Json]) -> Result<(), String> {
        let at = |j: &Json| -> Result<Pos2, String> { <[f32; 2]>::load(j).map(Into::into) };
        let button = |j: &Json| match j.text() { Some("right") => egui::PointerButton::Secondary, Some("middle") => egui::PointerButton::Middle, _ => egui::PointerButton::Primary };
        let mut now = self.ctx.input(|i| i.pointer.latest_pos()).unwrap_or_default();
        for e in l {
            let mods = |j: &Json| { let t = j.get("mods").text().unwrap_or(""); egui::Modifiers { shift: t.contains("shift"), ctrl: t.contains("ctrl"), alt: t.contains("alt"), command: t.contains("cmd"), mac_cmd: t.contains("cmd") } };
            let m = mods(e);
            let press = |pos, b, pressed| Event::PointerButton { pos, button: b, pressed, modifiers: m };
            let Json::Obj(f) = e else { return Err("événement illisible".into()) };
            let (k, v) = f.first().ok_or("événement vide")?;
            let q = &mut self.remote.script;
            match k.as_str() {
                "move" => { now = at(v)?; q.push_back(vec![Event::PointerMoved(now)]); }
                "down" => q.push_back(vec![press(now, button(v), true)]),
                "up" => q.push_back(vec![press(now, button(v), false)]),
                "click" => { now = at(v)?; let b = button(e.get("button")); for x in [Event::PointerMoved(now), Event::PointerMoved(now), press(now, b, true), press(now, b, false)] { q.push_back(vec![x]); } }
                "drag" => {
                    let p = <[f32; 4]>::load(v)?;
                    let (a, z) = (Pos2::new(p[0], p[1]), Pos2::new(p[2], p[3]));
                    let b = button(e.get("button"));
                    q.push_back(vec![Event::PointerMoved(a)]);
                    q.push_back(vec![press(a, b, true)]);
                    for i in 1..=12 { q.push_back(vec![Event::PointerMoved(a + (z - a) * (i as f32 / 12.0))]); }
                    q.push_back(vec![press(z, b, false)]);
                    now = z;
                }
                "wheel" => { let d = <[f32; 2]>::load(v)?; q.push_back(vec![Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(d[0], d[1]), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: m }]); }
                "key" => { let key = egui::Key::from_name(v.text().unwrap_or("")).ok_or("touche inconnue")?; for pressed in [true, false] { q.push_back(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: m }]); } }
                "text" => q.push_back(vec![Event::Text(v.text().unwrap_or("").into())]),
                "drop" => { let p = v.text().unwrap_or("").to_string(); self.dropped_test.push(p.into()); }
                "wait" => for _ in 0..v.num().unwrap_or(10.0) as usize { q.push_back(vec![]); },
                _ => return Err(format!("geste inconnu : {k}")),
            }
        }
        self.ctx.request_repaint();
        Ok(())
    }

    /// Called at the end of each frame.
    pub fn see_words(&mut self) {
        if !self.remote.gestures { return; }
        fn read(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, Pos2)>) {
            match s {
                egui::Shape::Vec(l) => l.iter().for_each(|s| read(s, clip, out)),
                egui::Shape::Text(t) => { let c = t.visual_bounding_rect().center(); if clip.contains(c) { out.push((t.galley.text().into(), c)); } }
                _ => {}
            }
        }
        let layers: Vec<_> = self.ctx.memory(|m| m.layer_ids().collect());
        self.remote.words = self.ctx.graphics(|g| { let mut l = vec![]; for id in layers { if let Some(p) = g.get(id) { p.all_entries().for_each(|s| read(&s.shape, s.clip_rect, &mut l)); } } l });
    }

    /// Called before each frame.
    pub fn play(&mut self, raw: &mut egui::RawInput) {
        if !self.remote.gestures { return; }
        if let Some(e) = self.remote.script.pop_front() {
            // The real mouse must not interfere with the scripted one.
            raw.events.retain(|e| !matches!(e, Event::PointerMoved(_) | Event::PointerGone | Event::PointerButton { .. }));
for x in &e { if let Event::PointerButton { modifiers, .. } | Event::Key { modifiers, .. } | Event::MouseWheel { modifiers, .. } = x { raw.events.push(Event::ModifiersChanged(*modifiers)); } }
            raw.focused = true;
            raw.events.extend(e);
            self.ctx.request_repaint();
        } else if self.remote.calls_seen > 0 { raw.events.retain(|e| !matches!(e, Event::PointerMoved(_) | Event::PointerGone)); }
    }

}
