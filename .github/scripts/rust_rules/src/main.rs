use std::{
    collections::{BTreeSet, HashMap},
    error::Error,
    fs,
    io::{self, BufRead},
    mem,
};
use syn::{
    visit::{self, Visit},
    Expr, Ident, Item, UseTree,
};

type Import<'a> = (&'a [syn::Attribute], &'a syn::Visibility, &'a Ident);

#[derive(Default)]
struct Rules<'a> {
    imports: HashMap<Import<'a>, usize>,
    reexports_keys: bool,
    asynchronous: bool,
    issues: BTreeSet<(usize, &'static str)>,
}

fn imported_key<'a>(tree: &'a UseTree, prefix: &[&str]) -> Option<&'a Ident> {
    let ident = match tree {
        UseTree::Group(group) => return group.items.iter().find_map(|t| imported_key(t, prefix)),
        UseTree::Path(path) if !prefix.is_empty() && path.ident == prefix[0] => {
            return imported_key(&path.tree, &prefix[1..]);
        }
        UseTree::Path(path) => &path.ident,
        UseTree::Name(name) => &name.ident,
        UseTree::Rename(rename) => &rename.ident,
        UseTree::Glob(_) => return None,
    };
    (prefix.is_empty() && (ident == "keys" || ident.to_string().starts_with("OPTION_")))
        .then_some(ident)
}

fn blocking_call(expr: &Expr) -> Option<&Ident> {
    match expr {
        Expr::MethodCall(call) if call.method == "block_on" => Some(&call.method),
        Expr::Call(call) => {
            let Expr::Path(func) = &*call.func else {
                return None;
            };
            let mut path = func.path.segments.iter().rev();
            let method = &path.next()?.ident;
            let owner = &path.next()?.ident;
            ((owner == "thread" && method == "sleep")
                || (owner == "Runtime" && (method == "new" || method == "block_on")))
                .then_some(method)
        }
        _ => None,
    }
}

impl<'ast> Visit<'ast> for Rules<'ast> {
    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        if !self.reexports_keys {
            if let Some(key) = imported_key(&node.tree, &["hbb_common", "config"]) {
                self.issues.insert((
                    key.span().start().line,
                    "import options via base::config::keys",
                ));
            }
        }
        if let UseTree::Path(root) = &node.tree {
            let line = root.ident.span().start().line;
            let key = (node.attrs.as_slice(), &node.vis, &root.ident);
            if let Some(prev) = self.imports.insert(key, line) {
                // The newly added import may precede the old one.
                for row in [prev, line] {
                    self.issues
                        .insert((row, "merge imports with the same visibility and attributes"));
                }
            }
        }
    }

    fn visit_item(&mut self, item: &'ast Item) {
        let outer = self.asynchronous;
        visit::visit_item(self, item);
        self.asynchronous = outer;
    }

    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        let outer = mem::take(&mut self.imports);
        visit::visit_item_mod(self, node);
        self.imports = outer;
    }

    fn visit_block(&mut self, block: &'ast syn::Block) {
        let outer = mem::take(&mut self.imports);
        visit::visit_block(self, block);
        self.imports = outer;
    }

    fn visit_signature(&mut self, sig: &'ast syn::Signature) {
        self.asynchronous = sig.asyncness.is_some();
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        let outer = self.asynchronous;
        match expr {
            Expr::Async(_) => self.asynchronous = true,
            Expr::Closure(c) => self.asynchronous = c.asyncness.is_some(),
            _ if outer => {
                if let Some(method) = blocking_call(expr) {
                    self.issues.insert((
                        method.span().start().line,
                        "avoid blocking an async executor or nesting runtimes",
                    ));
                }
            }
            _ => {}
        }
        visit::visit_expr(self, expr);
        self.asynchronous = outer;
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut failed = false;
    for row in io::stdin().lock().lines() {
        let row = row?;
        let (path, numbers) = row.rsplit_once('\t').ok_or("missing added lines")?;
        let added = numbers
            .split_whitespace()
            .map(str::parse)
            .collect::<Result<BTreeSet<usize>, _>>()?;
        let source = fs::read_to_string(path)?;
        let ast = syn::parse_file(&source).map_err(|e| format!("{path}: {e}"))?;
        let mut rules = Rules {
            reexports_keys: path == "libs/base/src/config/keys.rs",
            ..Rules::default()
        };
        rules.visit_file(&ast);
        for (line, message) in rules.issues {
            if added.contains(&line) {
                eprintln!("{path}:{line}: {message}");
                failed = true;
            }
        }
    }
    if failed {
        return Err("new Rust syntax violations".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn findings(source: &str) -> Vec<usize> {
        let file = syn::parse_file(source).unwrap();
        let mut rules = Rules::default();
        rules.visit_file(&file);
        rules.issues.into_iter().map(|(n, _)| n).collect()
    }

    #[test]
    fn imports_are_scoped_by_module_block_and_attributes() {
        let source = "use base::fs;
use base::config;
#[cfg(test)] use base::a;
pub use base::b;
mod nested { use base::fs; }
fn helper() { use base::fs; }";
        assert_eq!(findings(source), [1, 2]);
        assert_eq!(
            findings("use hbb_common::{log, config::{keys as opts}};"),
            [1]
        );
    }

    #[test]
    fn blocking_workers_are_separate_from_their_async_caller() {
        let source = "async fn read() {
  std::thread::sleep(timeout);
  tokio::task::spawn_blocking(|| thread::sleep(timeout));
  fn worker() { rt.block_on(work()); }
  rt.block_on(work());
}
fn run() { spawn(async { Runtime::new(); }); }";
        assert_eq!(findings(source), [2, 5, 7]);
    }
}
