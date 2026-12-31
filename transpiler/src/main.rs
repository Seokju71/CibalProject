mod ast;
mod check;
mod codegen;
mod diag;
mod fmt;
mod lexer;
mod lsp;
mod parser;
mod pkg;

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

use ast::{Item, Program};
use diag::Diagnostic;

struct LoadedModule {
    path: PathBuf,
    rel_name: String,
    stem: String,
    src: String,
    prog: Program,
    exports: HashMap<String, Item>,
}

fn mod_leaf(name: &str) -> String {
    name.rsplit('/').next().unwrap_or(name).to_string()
}

fn split_import_sym(raw: &str) -> (&str, &str) {
    match raw.split_once(':') {
        Some((orig, local)) => (orig, local),
        None => (raw, raw),
    }
}

fn rename_item(mut item: Item, new_name: &str) -> Item {
    match &mut item {
        Item::Fn(f) => f.name = new_name.to_string(),
        Item::Struct(s) => s.name = new_name.to_string(),
        Item::Enum(e) => e.name = new_name.to_string(),
        Item::Trait(t) => t.name = new_name.to_string(),
        Item::Const(c) => c.name = new_name.to_string(),
        _ => {}
    }
    item
}

fn collect_pub_exports(prog: &Program) -> HashMap<String, Item> {
    let mut out = HashMap::new();
    for item in &prog.items {
        match item {
            Item::Fn(f) if f.is_pub => {
                out.insert(f.name.clone(), item.clone());
            }
            Item::Struct(s) if s.is_pub => {
                out.insert(s.name.clone(), item.clone());
            }
            Item::Enum(e) if e.is_pub => {
                out.insert(e.name.clone(), item.clone());
            }
            Item::Trait(t) if t.is_pub => {
                out.insert(t.name.clone(), item.clone());
            }
            Item::Const(c) if c.is_pub => {
                out.insert(c.name.clone(), item.clone());
            }
            Item::Impl(imp) => {
                out.insert(format!("__impl_{}", imp.target_name), item.clone());
            }
            _ => {}
        }
    }
    out
}

fn resolve_import_path(base_dir: &Path, name: &str) -> PathBuf {
    let rel = format!("{}.cib", name);
    let local = base_dir.join(&rel);
    if local.exists() {
        return local;
    }
    if let Some(dep_path) = pkg::resolve_dependency_import(base_dir, name) {
        return dep_path;
    }
    let mut cur = Some(base_dir);
    for _ in 0..8 {
        if let Some(dir) = cur {
            let lib_cand = dir.join("lib").join(&rel);
            if lib_cand.exists() {
                return lib_cand;
            }
            cur = dir.parent();
        } else {
            break;
        }
    }
    if let Ok(lib_env) = env::var("CIBAL_LIB") {
        let cand = PathBuf::from(lib_env).join(&rel);
        if cand.exists() {
            return cand;
        }
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            for cand in [
                exe_dir.join("..").join("lib").join("cibal").join(&rel),
                exe_dir.join("..").join("lib").join(&rel),
            ] {
                if cand.exists() {
                    return cand;
                }
            }
        }
    }
    let cwd_lib = Path::new("lib").join(&rel);
    if cwd_lib.exists() {
        return cwd_lib;
    }
    local
}

fn load_module_recursive(
    file_path: &Path,
    rel_name: &str,
    visiting: &mut Vec<PathBuf>,
    visited: &mut HashSet<PathBuf>,
    order: &mut Vec<LoadedModule>,
) -> Result<(), (String, Diagnostic)> {
    let canon = fs::canonicalize(file_path).unwrap_or_else(|_| file_path.to_path_buf());
    if visited.contains(&canon) {
        return Ok(());
    }
    if let Some(pos) = visiting.iter().position(|p| p == &canon) {
        let mut chain: Vec<String> = visiting[pos..]
            .iter()
            .map(|p| {
                p.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("?")
                    .to_string()
            })
            .collect();
        chain.push(
            canon
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("?")
                .to_string(),
        );
        let msg = format!("cyclic import: {}", chain.join(" -> "));
        let name = file_path.display().to_string();
        return Err((String::new(), Diagnostic::new(&name, 1, 1, "E4001", msg)));
    }

    let path_str = file_path.display().to_string();
    let src = fs::read_to_string(file_path).map_err(|e| {
        (
            String::new(),
            Diagnostic::new(&path_str, 1, 1, "E9001", e.to_string()),
        )
    })?;
    let tokens = lexer::Lexer::new(&path_str, &src)
        .tokenize()
        .map_err(|d| (src.clone(), d))?;
    let prog = parser::Parser::new(&path_str, &src, tokens)
        .parse_program()
        .map_err(|d| (src.clone(), d))?;

    visiting.push(canon.clone());
    let base_dir = file_path.parent().unwrap_or_else(|| Path::new("."));
    for item in &prog.items {
        if let Item::Import { name, .. } = item {
            let dep_path = resolve_import_path(base_dir, name);
            load_module_recursive(&dep_path, name, visiting, visited, order)?;
        }
    }
    visiting.pop();
    visited.insert(canon.clone());

    let exports = collect_pub_exports(&prog);
    let file_stem = file_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("out");
    let stem = if file_stem == "lib" && rel_name != "lib" {
        mod_leaf(rel_name)
    } else {
        file_stem.to_string()
    };

    order.push(LoadedModule {
        path: canon,
        rel_name: rel_name.to_string(),
        stem,
        src,
        prog,
        exports,
    });
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: cibal [check|build|run|test|fmt|lsp|init|clean] <source.cib>");
        process::exit(2);
    }

    if args[1] == "clean" {
        let tmp = env::temp_dir();
        let mut removed = 0usize;
        if let Ok(entries) = fs::read_dir(&tmp) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let s = name.to_string_lossy();
                if s.starts_with("cibal_run_") || s.starts_with("cibal_test_") {
                    let p = entry.path();
                    if p.is_dir() && fs::remove_dir_all(&p).is_ok() {
                        removed += 1;
                    }
                }
            }
        }
        println!("cleaned {} temp director{} from {}", removed, if removed == 1 { "y" } else { "ies" }, tmp.display());
        return;
    }

    if args[1] == "init" {
        let dir = if args.len() >= 3 {
            Path::new(&args[2])
        } else {
            Path::new(".")
        };
        if let Err(e) = pkg::init_project(dir) {
            eprintln!("error: {}", e);
            process::exit(1);
        }
        println!("initialized Cibal project at {}", dir.display());
        return;
    }

    if args[1] == "lsp" {
        lsp::run_lsp_server();
        return;
    }

    if args[1] == "fmt" {
        let (mode, target) = if args.len() >= 4 && args[2] == "--check" {
            ("check", args[3].as_str())
        } else if args.len() >= 4 && args[2] == "--stdout" {
            ("stdout", args[3].as_str())
        } else if args.len() >= 3 {
            ("write", args[2].as_str())
        } else {
            eprintln!("usage: cibal fmt [--check|--stdout] <source.cib>");
            process::exit(2);
        };
        let src = match fs::read_to_string(target) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("{}:1:1: error[E9001]: {}", target, e);
                process::exit(2);
            }
        };
        let formatted = fmt::format_cibal(&src);
        match mode {
            "stdout" => print!("{}", formatted),
            "check" => {
                if formatted != src {
                    eprintln!("{}: needs formatting", target);
                    process::exit(1);
                }
            }
            _ => {
                if let Err(e) = fs::write(target, formatted) {
                    eprintln!("{}:1:1: error[E9001]: {}", target, e);
                    process::exit(2);
                }
            }
        }
        return;
    }

    let mut is_release = false;
    let mut is_debug_flag = false;
    let mut force_boundscheck = false;
    let (cmd, rest_start) = match args[1].as_str() {
        "check" | "build" | "run" | "test" => (args[1].as_str(), 2usize),
        _ => ("build", 1usize),
    };
    let mut path_opt: Option<&str> = None;
    for a in &args[rest_start..] {
        match a.as_str() {
            "--release" => is_release = true,
            "--debug" => is_debug_flag = true,
            "--boundscheck" => force_boundscheck = true,
            s if s.starts_with('-') => {
                eprintln!("unknown option: {}", s);
                process::exit(2);
            }
            p => {
                if path_opt.is_none() {
                    path_opt = Some(p);
                }
            }
        }
    }
    if is_release && is_debug_flag {
        eprintln!("error: cannot pass both --debug and --release");
        process::exit(2);
    }
    let manifest_entry: Option<String> = if path_opt.is_none() {
        pkg::find_manifest(Path::new("."))
            .map(|m| m.dir.join(m.entry).display().to_string())
    } else {
        None
    };
    let path = match path_opt.or(manifest_entry.as_deref()) {
        Some(p) => p,
        None => {
            eprintln!("usage: cibal {} [--debug|--release] [--boundscheck] <source.cib>", cmd);
            process::exit(2);
        }
    };

    let entry_path = Path::new(path);
    let entry_stem = entry_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("out")
        .to_string();

    let mut visiting = Vec::new();
    let mut visited = HashSet::new();
    let mut modules = Vec::new();
    if let Err((src, d)) =
        load_module_recursive(entry_path, &entry_stem, &mut visiting, &mut visited, &mut modules)
    {
        if src.is_empty() {
            eprintln!("{}", d);
        } else {
            eprintln!("{}", d.format_with_source(&src));
        }
        process::exit(if d.code == "E9001" { 2 } else { 1 });
    }

    // Build lookup by canonical path
    let mut exports_by_path: HashMap<PathBuf, HashMap<String, Item>> = HashMap::new();
    let mut expr_types_by_path: HashMap<PathBuf, HashMap<u32, ast::TypeRef>> = HashMap::new();
    for m in &modules {
        exports_by_path.insert(m.path.clone(), m.exports.clone());
    }

    // Check every module in topological order (deps first, entry last)
    for m in &modules {
        let base_dir = m.path.parent().unwrap_or_else(|| Path::new("."));
        let mut mod_imports: HashMap<String, HashMap<String, Item>> = HashMap::new();
        let mut direct_imports: Vec<Item> = Vec::new();

        for item in &m.prog.items {
            if let Item::Import {
                name,
                alias,
                items,
                span,
            } = item
            {
                let dep_file = resolve_import_path(base_dir, name);
                let dep_canon = fs::canonicalize(&dep_file).unwrap_or(dep_file);
                let Some(dep_exports) = exports_by_path.get(&dep_canon) else {
                    continue;
                };
                if !items.is_empty() {
                    if items.len() == 1 && items[0] == "*" {
                        for exported in dep_exports.values() {
                            direct_imports.push(exported.clone());
                        }
                    } else {
                        for raw_sym in items {
                            let (sym, local) = split_import_sym(raw_sym);
                            match dep_exports.get(sym) {
                                Some(exported) => {
                                    if sym != local {
                                        direct_imports.push(rename_item(exported.clone(), local));
                                    } else {
                                        direct_imports.push(exported.clone());
                                    }
                                    if let Some(imp) = dep_exports.get(&format!("__impl_{}", sym)) {
                                        let mut imp_c = imp.clone();
                                        if let Item::Impl(ref mut imp_d) = imp_c {
                                            imp_d.target_name = local.to_string();
                                        }
                                        direct_imports.push(imp_c);
                                    }
                                }
                                None => {
                                    let d = Diagnostic::new(
                                        &m.path.display().to_string(),
                                        span.line,
                                        span.col,
                                        "E3003",
                                        format!(
                                            "public item '{}' not found in module '{}'",
                                            sym, name
                                        ),
                                    );
                                    eprintln!("{}", d.format_with_source(&m.src));
                                    process::exit(1);
                                }
                            }
                        }
                    }
                } else {
                    let key = alias.clone().unwrap_or_else(|| mod_leaf(name));
                    mod_imports.insert(key, dep_exports.clone());
                    if alias.is_none() {
                        for exported in dep_exports.values() {
                            direct_imports.push(exported.clone());
                        }
                    }
                }
            }
        }

        let m_path_str = m.path.display().to_string();
        let mut tc = check::types::TypeChecker::new(&m_path_str);
        tc.set_imports(mod_imports, direct_imports);
        if let Err(d) = tc.check_program(&m.prog) {
            eprintln!("{}", d.format_with_source(&m.src));
            process::exit(1);
        }
        expr_types_by_path.insert(m.path.clone(), tc.take_expr_types());
        for w in tc.take_warnings() {
            eprintln!("{}", w.format_with_source(&m.src));
        }
        let mut oc = check::ownership::OwnershipChecker::new(&m_path_str);
        let mut imp_span_fns: HashMap<String, Vec<usize>> = HashMap::new();
        let mut imp_span_methods: HashMap<String, Vec<usize>> = HashMap::new();
        for item in &m.prog.items {
            if let Item::Import {
                name, alias, items, ..
            } = item
            {
                let dep_path = resolve_import_path(base_dir, name);
                let dep_canon = fs::canonicalize(&dep_path).unwrap_or(dep_path);
                if let Some(dep_exports) = exports_by_path.get(&dep_canon) {
                    if !items.is_empty() {
                        if items.len() == 1 && items[0] == "*" {
                            let key = alias.clone().unwrap_or_else(|| mod_leaf(name));
                            for (sym, exp) in dep_exports {
                                if let Item::Fn(f) = exp {
                                    let idxs = check::ownership::OwnershipChecker::span_ret_param_indices(&f);
                                    if !idxs.is_empty() {
                                        imp_span_fns.insert(format!("{}.{}", key, sym), idxs.clone());
                                        imp_span_fns.insert(sym.clone(), idxs);
                                    }
                                }
                                if let Item::Impl(imp) = exp {
                                    for mth in &imp.methods {
                                        let idxs = check::ownership::OwnershipChecker::span_ret_param_indices(mth);
                                        if !idxs.is_empty() {
                                            imp_span_methods.insert(mth.name.clone(), idxs);
                                        }
                                    }
                                }
                            }
                        } else {
                            for raw_sym in items {
                                let (sym, local) = split_import_sym(raw_sym);
                                if let Some(Item::Fn(f)) = dep_exports.get(sym) {
                                    let idxs = check::ownership::OwnershipChecker::span_ret_param_indices(&f);
                                    if !idxs.is_empty() {
                                        imp_span_fns.insert(local.to_string(), idxs);
                                    }
                                }
                            }
                        }
                    } else {
                        let key = alias.clone().unwrap_or_else(|| mod_leaf(name));
                        for (sym, exp) in dep_exports {
                            if let Item::Fn(f) = exp {
                                let idxs = check::ownership::OwnershipChecker::span_ret_param_indices(&f);
                                if !idxs.is_empty() {
                                    imp_span_fns.insert(format!("{}.{}", key, sym), idxs.clone());
                                    if alias.is_none() {
                                        imp_span_fns.insert(sym.clone(), idxs);
                                    }
                                }
                            }
                            if let Item::Impl(imp) = exp {
                                for mth in &imp.methods {
                                    let idxs = check::ownership::OwnershipChecker::span_ret_param_indices(mth);
                                    if !idxs.is_empty() {
                                        imp_span_methods.insert(mth.name.clone(), idxs);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        oc.set_imported_span_ret_params(imp_span_fns, imp_span_methods);
        if let Err(d) = oc.check_program(&m.prog) {
            eprintln!("{}", d.format_with_source(&m.src));
            process::exit(1);
        }
        if let Err(d) = check::optional::OptionalChecker::new(&m_path_str).check_program(&m.prog) {
            eprintln!("{}", d.format_with_source(&m.src));
            process::exit(1);
        }
        let mut rtc = check::realtime::RealtimeChecker::new(&m_path_str);
        let mut rt_imports = HashSet::new();
        let mut rt_method_imports = HashSet::new();
        for item in &m.prog.items {
            if let Item::Import {
                name, alias, items, ..
            } = item
            {
                let dep_path = resolve_import_path(base_dir, name);
                let dep_canon = fs::canonicalize(&dep_path).unwrap_or(dep_path);
                if let Some(dep_exports) = exports_by_path.get(&dep_canon) {
                    if !items.is_empty() {
                        if items.len() == 1 && items[0] == "*" {
                            for (sym, exp) in dep_exports {
                                if let Item::Fn(f) = exp {
                                    if f.is_realtime {
                                        rt_imports.insert(sym.clone());
                                    }
                                }
                                if let Item::Impl(imp) = exp {
                                    for mth in &imp.methods {
                                        if mth.is_realtime {
                                            rt_method_imports.insert(mth.name.clone());
                                        }
                                    }
                                }
                            }
                        } else {
                            for raw_sym in items {
                                let (sym, local) = split_import_sym(raw_sym);
                                if let Some(Item::Fn(f)) = dep_exports.get(sym) {
                                    if f.is_realtime {
                                        rt_imports.insert(local.to_string());
                                    }
                                }
                            }
                        }
                    } else {
                        let key = alias.clone().unwrap_or_else(|| mod_leaf(name));
                        for (sym, exp) in dep_exports {
                            if let Item::Fn(f) = exp {
                                if f.is_realtime {
                                    rt_imports.insert(format!("{}.{}", key, sym));
                                    if alias.is_none() {
                                        rt_imports.insert(sym.clone());
                                    }
                                }
                            }
                            if let Item::Impl(imp) = exp {
                                for mth in &imp.methods {
                                    if mth.is_realtime {
                                        rt_method_imports.insert(mth.name.clone());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        rtc.set_imported_realtime(rt_imports);
        rtc.set_imported_realtime_methods(rt_method_imports);
        if let Err(d) = rtc.check_program(&m.prog) {
            eprintln!("{}", d.format_with_source(&m.src));
            process::exit(1);
        }
    }

    if cmd == "check" {
        return;
    }

    let out_dir: PathBuf = if cmd == "run" {
        env::temp_dir().join(format!("cibal_run_{}", entry_stem))
    } else {
        entry_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf()
    };
    if let Err(e) = fs::create_dir_all(&out_dir) {
        eprintln!("{}:1:1: error[E9001]: {}", out_dir.display(), e);
        process::exit(2);
    }

    let last_idx = modules.len() - 1;
    let mut cpp_files: Vec<PathBuf> = Vec::new();
    for (idx, m) in modules.iter().enumerate() {
        let mut cg = codegen::Codegen::new(&m.stem);
        let mut imported_rets: HashMap<String, ast::TypeRef> = HashMap::new();
        let mut imported_fn_pnames: HashMap<String, Vec<String>> = HashMap::new();
        let mut imported_method_pnames: HashMap<(String, String), Vec<String>> = HashMap::new();
        let mut imported_method_rets: HashMap<(String, String), ast::TypeRef> = HashMap::new();
        let mut imported_structs: Vec<ast::StructDecl> = Vec::new();
        let base_dir = m.path.parent().unwrap_or_else(|| Path::new("."));
        for item in &m.prog.items {
            if let Item::Import {
                name, alias, items, ..
            } = item
            {
                let dep_path = resolve_import_path(base_dir, name);
                let dep_canon = fs::canonicalize(&dep_path).unwrap_or(dep_path);
                if let Some(dep_exports) = exports_by_path.get(&dep_canon) {
                    if !items.is_empty() {
                        if items.len() == 1 && items[0] == "*" {
                            for (sym, exp) in dep_exports {
                                if let Item::Struct(s) = exp {
                                    imported_structs.push(s.clone());
                                }
                                if let Item::Fn(f) = exp {
                                    if let Some(rt) = &f.ret_ty {
                                        imported_rets.insert(sym.clone(), rt.clone());
                                    }
                                    imported_fn_pnames.insert(
                                        sym.clone(),
                                        f.params.iter().map(|p| p.name.clone()).collect(),
                                    );
                                }
                                if let Item::Impl(imp) = exp {
                                    for mth in &imp.methods {
                                        let pnames: Vec<String> = mth
                                            .params
                                            .iter()
                                            .filter(|p| !matches!(p.kind, ast::ParamKind::SelfRef | ast::ParamKind::SelfMut))
                                            .map(|p| p.name.clone())
                                            .collect();
                                        imported_method_pnames
                                            .insert((imp.target_name.clone(), mth.name.clone()), pnames);
                                        if let Some(rt) = &mth.ret_ty {
                                            imported_method_rets.insert(
                                                (imp.target_name.clone(), mth.name.clone()),
                                                rt.clone(),
                                            );
                                        }
                                    }
                                }
                            }
                        } else {
                            for raw_sym in items {
                                let (sym, local) = split_import_sym(raw_sym);
                                if let Some(Item::Struct(s)) = dep_exports.get(sym) {
                                    let mut sc = s.clone();
                                    sc.name = local.to_string();
                                    imported_structs.push(sc);
                                }
                                if let Some(Item::Fn(f)) = dep_exports.get(sym) {
                                    if let Some(rt) = &f.ret_ty {
                                        imported_rets.insert(local.to_string(), rt.clone());
                                    }
                                    imported_fn_pnames.insert(
                                        local.to_string(),
                                        f.params.iter().map(|p| p.name.clone()).collect(),
                                    );
                                }
                                if let Some(Item::Impl(imp)) = dep_exports.get(&format!("__impl_{}", sym)) {
                                    for mth in &imp.methods {
                                        let pnames: Vec<String> = mth
                                            .params
                                            .iter()
                                            .filter(|p| !matches!(p.kind, ast::ParamKind::SelfRef | ast::ParamKind::SelfMut))
                                            .map(|p| p.name.clone())
                                            .collect();
                                        imported_method_pnames
                                            .insert((local.to_string(), mth.name.clone()), pnames);
                                        if let Some(rt) = &mth.ret_ty {
                                            imported_method_rets.insert(
                                                (local.to_string(), mth.name.clone()),
                                                rt.clone(),
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        let key = alias.clone().unwrap_or_else(|| mod_leaf(name));
                        for (sym, exp) in dep_exports {
                            if let Item::Struct(s) = exp {
                                imported_structs.push(s.clone());
                            }
                            if let Item::Fn(f) = exp {
                                if let Some(rt) = &f.ret_ty {
                                    imported_rets.insert(format!("{}.{}", key, sym), rt.clone());
                                    if alias.is_none() {
                                        imported_rets.insert(sym.clone(), rt.clone());
                                    }
                                }
                                if alias.is_none() {
                                    imported_fn_pnames.insert(
                                        sym.clone(),
                                        f.params.iter().map(|p| p.name.clone()).collect(),
                                    );
                                }
                            }
                            if alias.is_none() {
                                if let Item::Impl(imp) = exp {
                                    for mth in &imp.methods {
                                        let pnames: Vec<String> = mth
                                            .params
                                            .iter()
                                            .filter(|p| !matches!(p.kind, ast::ParamKind::SelfRef | ast::ParamKind::SelfMut))
                                            .map(|p| p.name.clone())
                                            .collect();
                                        imported_method_pnames
                                            .insert((imp.target_name.clone(), mth.name.clone()), pnames);
                                        if let Some(rt) = &mth.ret_ty {
                                            imported_method_rets.insert(
                                                (imp.target_name.clone(), mth.name.clone()),
                                                rt.clone(),
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if cmd == "test" && idx == last_idx {
            cg.set_test_mode(true);
        }
        cg.set_imported_fn_rets(imported_rets);
        cg.set_imported_param_names(imported_fn_pnames, imported_method_pnames);
        cg.set_imported_structs(imported_structs);
        cg.set_imported_method_rets(imported_method_rets);
        if let Some(et) = expr_types_by_path.remove(&m.path) {
            cg.set_expr_types(et);
        }
        if idx != last_idx {
            cg.set_namespace(Some(format!("cb_mod_{}", mod_leaf(&m.rel_name))));
        }
        let gen = cg.generate(&m.prog);
        let rel_dir = Path::new(&m.rel_name)
            .parent()
            .unwrap_or_else(|| Path::new(""));
        let target_dir = out_dir.join(rel_dir);
        if let Err(e) = fs::create_dir_all(&target_dir) {
            eprintln!("{}:1:1: error[E9001]: {}", target_dir.display(), e);
            process::exit(2);
        }
        let h_path = target_dir.join(format!("{}.h", m.stem));
        let cpp_path = target_dir.join(format!("{}.cpp", m.stem));
        if let Err(e) = fs::write(&h_path, gen.header) {
            eprintln!("{}:1:1: error[E9001]: {}", h_path.display(), e);
            process::exit(2);
        }
        if let Err(e) = fs::write(&cpp_path, gen.source) {
            eprintln!("{}:1:1: error[E9001]: {}", cpp_path.display(), e);
            process::exit(2);
        }
        cpp_files.push(cpp_path);
        if cmd == "build" {
            println!(
                "generated {} and {}",
                h_path.display(),
                target_dir.join(format!("{}.cpp", m.stem)).display()
            );
        }
    }

    if cmd == "build" {
        return;
    }

    let bin_name = if cfg!(windows) {
        format!("{}.exe", entry_stem)
    } else {
        entry_stem.clone()
    };
    let bin_path = out_dir.join(&bin_name);
    let cxx = if let Ok(env_cxx) = env::var("CXX") {
        env_cxx
    } else if cfg!(windows) && Command::new("cl").arg("/?").output().is_ok() {
        "cl".to_string()
    } else if Command::new("clang++").arg("--version").output().is_ok() {
        "clang++".to_string()
    } else {
        "g++".to_string()
    };
    let is_msvc = {
        let low = Path::new(&cxx)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&cxx)
            .to_ascii_lowercase();
        low == "cl" || low == "cl.exe"
    };
    let mut compile_cmd = Command::new(&cxx);
    if is_msvc {
        compile_cmd.args(["/nologo", "/std:c++14", "/EHsc"]);
        if is_release {
            compile_cmd.args(["/O2", "/GL", "/DNDEBUG"]);
        } else {
            compile_cmd.arg("/Zi");
        }
        if force_boundscheck {
            compile_cmd.arg("/DCB_BOUNDSCHECK=1");
        }
        let fo_dir = format!("{}{}", out_dir.display(), std::path::MAIN_SEPARATOR);
        compile_cmd.arg(format!("/Fo:{}", fo_dir));
        compile_cmd.arg(format!("/Fe:{}", bin_path.display()));
        for cpp in &cpp_files {
            compile_cmd.arg(cpp);
        }
    } else {
        compile_cmd.args(["-std=c++11"]);
        if is_release {
            compile_cmd.args(["-O2", "-flto", "-DNDEBUG"]);
        } else {
            compile_cmd.arg("-g");
        }
        if force_boundscheck {
            compile_cmd.arg("-DCB_BOUNDSCHECK=1");
        }
        for cpp in &cpp_files {
            compile_cmd.arg(cpp);
        }
        compile_cmd.arg("-o").arg(&bin_path);
    }
    // Collect @link("...") directives across all modules (deduplicated, OS-aware)
    let mut seen_libs = HashSet::new();
    let mut link_libs = Vec::new();
    fn cfg_matches_host(cond: &str) -> bool {
        match cond.trim() {
            "linux" => cfg!(target_os = "linux"),
            "macos" => cfg!(target_os = "macos"),
            "windows" => cfg!(target_os = "windows"),
            "unix" => cfg!(unix),
            _ => true,
        }
    }
    fn collect_links(items: &[Item], seen: &mut HashSet<String>, out: &mut Vec<String>) {
        for item in items {
            match item {
                Item::Link { lib, .. } => {
                    if cfg!(windows) && lib == "pthread" {
                        continue;
                    }
                    if !lib.is_empty() && seen.insert(lib.clone()) {
                        out.push(lib.clone());
                    }
                }
                Item::Cfg { cond, item: inner, .. } => {
                    if cfg_matches_host(cond) {
                        collect_links(std::slice::from_ref(inner.as_ref()), seen, out);
                    }
                }
                _ => {}
            }
        }
    }
    for m in &modules {
        collect_links(&m.prog.items, &mut seen_libs, &mut link_libs);
    }
    if is_msvc {
        let msvc_libs: Vec<String> = link_libs
            .iter()
            .filter(|l| l.as_str() != "m" && l.as_str() != "pthread")
            .map(|l| format!("{}.lib", l))
            .collect();
        if is_release || !msvc_libs.is_empty() {
            compile_cmd.arg("/link");
            if is_release {
                compile_cmd.arg("/LTCG");
            }
            for lib in &msvc_libs {
                compile_cmd.arg(lib);
            }
        }
    } else {
        for lib in &link_libs {
            compile_cmd.arg(format!("-l{}", lib));
        }
    }
    match compile_cmd.status() {
        Ok(st) if st.success() => {}
        Ok(_) => {
            eprintln!(
                "{}:1:1: error[E9002]: C++11 compiler rejected generated code",
                path
            );
            process::exit(1);
        }
        Err(e) => {
            eprintln!(
                "{}:1:1: error[E9002]: failed to invoke {}: {}",
                path, cxx, e
            );
            process::exit(2);
        }
    }
    match Command::new(&bin_path).status() {
        Ok(st) => process::exit(st.code().unwrap_or(1)),
        Err(e) => {
            eprintln!(
                "{}:1:1: error[E9001]: failed to execute {}: {}",
                bin_path.display(),
                e,
                path
            );
            process::exit(2);
        }
    }
}
