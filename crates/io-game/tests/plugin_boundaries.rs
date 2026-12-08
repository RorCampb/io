//! Complement Clippy's resolved API checks with Cargo edges and literal bindings.
//! This test only reads the other packages. It does not link the application.
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};
use syn::{
    spanned::Spanned,
    visit::{self, Visit},
    Expr, Lit, Member,
};

#[derive(Deserialize)]
struct Workspace {
    workspace_root: PathBuf,
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    manifest_path: PathBuf,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
    kind: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Layer {
    Core,
    Plugin,
    Host,
}

fn workspace() -> Workspace {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--no-deps", "--format-version=1"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

impl Package {
    fn layer(&self, root: &Path) -> Layer {
        match self.name.as_str() {
            "io" | "io-editor" | "io-scene" => Layer::Host,
            "io-encounter" | "io-playground" | "io-village" => Layer::Plugin,
            _ if self.manifest_path.starts_with(root.join("plugins")) => Layer::Plugin,
            _ => Layer::Core,
        }
    }
}

#[test]
fn core_stays_independent_and_plugins_do_not_import_the_host() {
    let ws = workspace();
    let layers: HashMap<_, _> = ws
        .packages
        .iter()
        .map(|p| (&p.name, p.layer(&ws.workspace_root)))
        .collect();
    for package in &ws.packages {
        // Cargo reports the original name even for renamed or optional dependencies.
        for dep in &package.dependencies {
            if dep.kind.as_deref() != Some("dev")
                && layers
                    .get(&dep.name)
                    .is_some_and(|layer| *layer > layers[&package.name])
            {
                panic!(
                    "{} depends on {}. Compose concrete implementations at the application boundary.",
                    package.name, dep.name
                );
            }
        }
    }
}

fn integer(expr: &Expr) -> bool {
    matches!(expr, Expr::Lit(l) if matches!(l.lit, Lit::Int(_)))
}

fn duration(expr: &Expr) -> bool {
    match expr {
        Expr::Path(p) => p.path.is_ident("dt") || p.path.is_ident("seconds"),
        Expr::Field(f) => matches!(&f.member, Member::Named(name) if name == "seconds"),
        Expr::Reference(r) => duration(&r.expr),
        _ => false,
    }
}

fn step_limit(expr: &Expr) -> bool {
    match expr {
        Expr::Lit(syn::ExprLit {
            lit: Lit::Float(number),
            ..
        }) => number
            .base10_parse::<f32>()
            .is_ok_and(|seconds| seconds == io_world::MAX_PHYSICS_STEP_SECONDS),
        Expr::Paren(p) => step_limit(&p.expr),
        Expr::Range(r) => r.end.as_deref().is_some_and(step_limit),
        _ => false,
    }
}

const TICK: &str = "validate simulation durations with io_game::Tick::is_valid_duration";
const BINDING: &str = "bind an Item ID from the scene, independent of storage order";
const VERSION: &str = "declare the framework version with io_game::PluginInfo::new";
const ASSET: &str = "resolve asset and rig bindings at the application boundary";
const WEAPON: &str = "derive the grip and weapon directions from the resolved weapon binding";

// Read just the two manifests, never the character meshes or animations.
fn rig_literal(value: &str) -> bool {
    static NAMES: OnceLock<HashSet<String>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        let mut names = HashSet::new();
        for source in [
            include_str!("../../../assets/action-adventure/package.json"),
            include_str!("../../../assets/weapon-animations/package.json"),
        ] {
            let package: serde_json::Value = serde_json::from_str(source).unwrap();
            for asset in package["assets"].as_array().unwrap() {
                for field in ["nodes", "clips"] {
                    if let Some(roles) = asset["rig"][field].as_object() {
                        names.extend(roles.values().map(|v| v.as_str().unwrap().to_owned()));
                    }
                }
            }
        }
        names
    });
    value.contains("mixamorig:") || names.contains(value)
}

fn fixed_weapon_frame(path: &syn::Path) -> bool {
    let mut parts = path.segments.iter().rev();
    let Some(last) = parts.next() else {
        return false;
    };
    last.ident == "PALM_OFFSET"
        || (matches!(
            last.ident.to_string().as_str(),
            "X" | "Y" | "Z" | "NEG_X" | "NEG_Y" | "NEG_Z"
        ) && parts
            .next()
            .is_some_and(|p| p.ident == "V" || p.ident == "Vec3"))
}

fn violation(expr: &Expr) -> Option<&'static str> {
    match expr {
        Expr::Struct(s)
            if s.path.segments.last()?.ident == "PluginInfo"
                && s.fields.iter().any(|f| {
                    matches!(&f.member, Member::Named(n) if n == "version") && integer(&f.expr)
                }) =>
        {
            Some(VERSION)
        }
        Expr::MethodCall(c) if c.method == "item" && integer(c.args.first()?) => Some(BINDING),
        Expr::Index(i)
            if matches!(&*i.expr, Expr::MethodCall(c) if c.method == "items")
                && integer(&i.index) =>
        {
            Some(BINDING)
        }
        Expr::MethodCall(c)
            if c.method == "node"
                && matches!(c.args.first()?, Expr::Lit(l) if matches!(l.lit, Lit::Str(_))) =>
        {
            Some(ASSET)
        }
        Expr::MethodCall(c)
            if c.method == "contains" && duration(c.args.first()?) && step_limit(&c.receiver) =>
        {
            Some(TICK)
        }
        Expr::Binary(b)
            if matches!(
                b.op,
                syn::BinOp::Lt(_) | syn::BinOp::Le(_) | syn::BinOp::Gt(_) | syn::BinOp::Ge(_)
            ) && ((duration(&b.left) && step_limit(&b.right))
                || (duration(&b.right) && step_limit(&b.left))) =>
        {
            Some(TICK)
        }
        _ => None,
    }
}

#[derive(Default)]
struct Bindings {
    combat: bool,
    errors: Vec<(usize, &'static str)>,
}

impl Bindings {
    fn macro_literals(&mut self, tokens: proc_macro2::TokenStream) {
        // Macro arguments such as format!("mixamorig:{side}Hand") are opaque to syn.
        for token in tokens {
            match token {
                proc_macro2::TokenTree::Group(g) => self.macro_literals(g.stream()),
                proc_macro2::TokenTree::Literal(l) => {
                    if let Ok(s) =
                        syn::parse2::<syn::LitStr>(proc_macro2::TokenTree::Literal(l).into())
                    {
                        self.visit_lit_str(&s);
                    }
                }
                _ => {}
            }
        }
    }
}

fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("test")
            || a.path().is_ident("cfg") && a.parse_args::<syn::Ident>().is_ok_and(|i| i == "test")
    })
}

impl<'ast> Visit<'ast> for Bindings {
    fn visit_lit_str(&mut self, literal: &'ast syn::LitStr) {
        let value = literal.value();
        if value.starts_with("assets/") || value.contains("/assets/") || rig_literal(&value) {
            self.errors.push((literal.span().start().line, ASSET));
        }
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        self.macro_literals(mac.tokens.clone());
    }

    fn visit_item_mod(&mut self, module: &'ast syn::ItemMod) {
        if !test_only(&module.attrs) {
            visit::visit_item_mod(self, module);
        }
    }

    fn visit_item_fn(&mut self, function: &'ast syn::ItemFn) {
        if !test_only(&function.attrs) {
            visit::visit_item_fn(self, function);
        }
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        if let Some(message) = violation(expr) {
            self.errors.push((expr.span().start().line, message));
        }
        if self.combat && matches!(expr, Expr::Path(p) if fixed_weapon_frame(&p.path)) {
            self.errors.push((expr.span().start().line, WEAPON));
        }
        visit::visit_expr(self, expr);
    }
}

fn check_sources(dir: &Path, errors: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if !path.ends_with("tests") {
                check_sources(&path, errors);
            }
            continue;
        }
        let name = path.file_name().unwrap().to_str().unwrap();
        if !name.ends_with(".rs") || name == "tests.rs" || name.ends_with("_tests.rs") {
            continue;
        }
        let file = syn::parse_file(&fs::read_to_string(&path).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        if test_only(&file.attrs) {
            continue;
        }
        let mut bindings = Bindings {
            combat: path.ends_with("io-playground/src/combat.rs")
                || path.ends_with("io-playground/src/combat/weapon.rs"),
            ..Default::default()
        };
        bindings.visit_file(&file);
        for (line, message) in bindings.errors {
            errors.push(format!("{}:{line}: {message}", path.display()));
        }
    }
}

#[test]
fn plugins_and_game_services_use_bound_values() {
    let ws = workspace();
    let mut errors = Vec::new();
    for package in ws.packages {
        if package.layer(&ws.workspace_root) == Layer::Plugin
            || matches!(
                package.name.as_str(),
                "io-game" | "io-traversal" | "io-perception"
            )
        {
            check_sources(
                &package.manifest_path.parent().unwrap().join("src"),
                &mut errors,
            );
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

#[test]
fn catches_literal_bindings_without_banning_tuning_or_fixtures() {
    let mut bindings = Bindings::default();
    let limit = io_world::MAX_PHYSICS_STEP_SECONDS;
    bindings.visit_file(&syn::parse_quote! {
        fn bad() {
            io_game::PluginInfo { id: "example", version: 1 };
            view.item(71_u64);
            view.items()[0];
            skeleton.node("RightHand");
            load("assets/demo.gltf");
            if dt > #limit || !(0. ..= #limit).contains(&input.seconds) {}
        }
        fn good() {
            PluginInfo::new("example");
            view.item(actor);
            view.items()[index];
            skeleton.nodes().get(binding.hand);
            let braking = 0.25;
            if distance > 0.25 || Tick::is_valid_duration(dt) {}
        }
        #[cfg(test)]
        mod fixture { fn example() { world.item(1); } }
        #[test]
        fn inline_fixture() { world.item(2); }
    });
    let messages: Vec<_> = bindings.errors.iter().map(|(_, msg)| *msg).collect();
    assert_eq!(
        messages,
        [VERSION, BINDING, BINDING, ASSET, ASSET, TICK, TICK]
    );
}

#[test]
fn catches_imported_names_and_fixed_weapon_frames() {
    let mut bindings = Bindings {
        combat: true,
        ..Default::default()
    };
    bindings.visit_file(&syn::parse_quote! {
        const BONE: &str = "mixamorig:LeftHand";
        fn bad() {
            format!("mixamorig:{side}Arm");
            let punch = "punching".to_owned();
            let guard = "body_block";
            let attack = ["2hand_idle", "stable_sword_inward_slash", "stable_sword_outward_slash"];
            let axis = reference * V::X;
            let pole = -glam::Vec3::Z;
            let grip = weapon::PALM_OFFSET;
        }
        fn good() {
            let axis = binding.grip.rotation.rotate(binding.mesh_axis);
            let pole = binding.elbow_pole;
            let offset = binding.grip.translation;
            let clip = model.clips()[rig.punch];
        }
        #[cfg(test)]
        mod tests { const CLIP: &str = "punching"; }
    });
    let messages: Vec<_> = bindings.errors.iter().map(|(_, msg)| *msg).collect();
    assert_eq!(
        messages,
        [ASSET, ASSET, ASSET, ASSET, ASSET, ASSET, ASSET, WEAPON, WEAPON, WEAPON]
    );
}
