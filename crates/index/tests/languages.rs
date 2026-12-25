//! Links in small projects of several kinds, from files on disk to the memory.

use std::{fs, time::Duration};
use store::Store;

fn check(files: &[(&str, &str)], expected: &[(&str, &str)]) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project");
    for (path, text) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let store = Store::open_at(&dir.path().join("db/memory.db"), &root).unwrap();
    index::sync(&store, Duration::from_secs(60)).unwrap();
    let mut expected: Vec<_> = expected.iter().map(|(from, to)| ((*from).to_owned(), (*to).to_owned())).collect();
    expected.sort();
    assert_eq!(store.links().unwrap(), expected);
}

#[test]
fn typescript_with_aliases_and_packages() {
    check(
        &[
            ("package.json", r#"{"author": {"name": "util"}, "name": "whole", "workspaces": ["packages/*"]}"#),
            ("apps/web/tsconfig.json", "{\n // \"paths\": {}\n \"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@ui/*\": [\"src/ui/*\"], \"#conf\": [\"./src/conf.ts\"]}}\n}"),
            ("apps/web/src/main.tsx", "import {\n  Button,\n} from '@ui/button'\nimport c from '#conf'\nimport { t } from '@acme/util'\nimport d from '@acme/util/date'\nimport React from 'react'\nimport list from 'src/list'\nconst Page = lazy(() => import('./pages'))\nexport * from './list.js'\n"),
            ("apps/web/src/ui/button.tsx", "import styles from './button.module.css'\n"),
            ("apps/web/src/ui/button.module.css", "a{}"),
            ("apps/web/src/conf.ts", "export default 1"),
            ("apps/web/src/list.ts", "export default 1"),
            ("apps/web/src/react.ts", "export default 1"),
            ("apps/web/src/pages/index.tsx", "import x from '../../../outside'\n"),
            ("packages/util/package.json", r#"{"name": "@acme/util"}"#),
            ("packages/util/src/index.ts", "export * from './date'"),
            ("packages/util/src/date.ts", "export const d = 1"),
        ],
        &[
            ("apps/web/src/main.tsx", "apps/web/src/ui/button.tsx"),
            ("apps/web/src/main.tsx", "apps/web/src/conf.ts"),
            ("apps/web/src/main.tsx", "apps/web/src/list.ts"),
            ("apps/web/src/main.tsx", "apps/web/src/pages/index.tsx"),
            ("apps/web/src/main.tsx", "packages/util/src/index.ts"),
            ("apps/web/src/main.tsx", "packages/util/src/date.ts"),
            ("apps/web/src/ui/button.tsx", "apps/web/src/ui/button.module.css"),
            ("packages/util/src/index.ts", "packages/util/src/date.ts"),
            // Named in its settings.
            ("apps/web/tsconfig.json", "apps/web/src/conf.ts"),
        ],
    );
}

#[test]
fn python_packages_in_a_monorepo() {
    check(
        &[
            ("libs/shop/src/shop/__init__.py", "from .cart import Cart\n"),
            ("libs/shop/src/shop/cart.py", "import json\nfrom . import tax\nfrom .db.models import (\n    Row,\n)\n"),
            ("libs/shop/src/shop/json.py", "x = 1\n"),
            ("libs/shop/src/shop/tax.py", "from shop.db import models\n"),
            ("libs/shop/src/shop/db/__init__.py", ""),
            ("libs/shop/src/shop/db/models.py", "from ..tax import rate\nfrom ... import nothing\n"),
            ("libs/shop/tests/test_cart.py", "import shop.cart as c\nfrom shop import tax\nimport os, sys\n"),
            ("apps/api/main.py", "import shop\nfrom helpers import go\n"),
            ("apps/api/helpers.py", "def go(): pass\n"),
        ],
        &[
            ("libs/shop/src/shop/__init__.py", "libs/shop/src/shop/cart.py"),
            ("libs/shop/src/shop/cart.py", "libs/shop/src/shop/tax.py"),
            ("libs/shop/src/shop/cart.py", "libs/shop/src/shop/db/models.py"),
            ("libs/shop/src/shop/tax.py", "libs/shop/src/shop/db/__init__.py"),
            ("libs/shop/src/shop/tax.py", "libs/shop/src/shop/db/models.py"),
            ("libs/shop/src/shop/db/models.py", "libs/shop/src/shop/tax.py"),
            ("libs/shop/tests/test_cart.py", "libs/shop/src/shop/__init__.py"),
            ("libs/shop/tests/test_cart.py", "libs/shop/src/shop/cart.py"),
            ("libs/shop/tests/test_cart.py", "libs/shop/src/shop/tax.py"),
            ("apps/api/main.py", "libs/shop/src/shop/__init__.py"),
            ("apps/api/main.py", "apps/api/helpers.py"),
        ],
    );
}

#[test]
fn go_packages() {
    check(
        &[
            ("go.mod", "module example.com/shop\n\ngo 1.22\n"),
            ("main.go", "package main\n\nimport (\n\t\"fmt\"\n\n\tpay \"example.com/shop/internal/pay\"\n\t// \"example.com/shop/old\"\n\t\"example.com/shopping/other\"\n)\n"),
            ("internal/pay/pay.go", "package pay\n\nimport \"example.com/shop/old\"\n"),
            ("internal/pay/card.go", "package pay\n"),
            ("internal/pay/pay_test.go", "package pay\n"),
            ("old/old.go", "package old\n\nimport \"fmt\"\n"),
            ("fmt/fmt.go", "package fmt\n"),
        ],
        &[("main.go", "internal/pay/pay.go"), ("main.go", "internal/pay/card.go"), ("internal/pay/pay.go", "old/old.go")],
    );
}

#[test]
fn pages_and_styles() {
    check(
        &[
            ("public/index.html", "<link rel=\"stylesheet\" href=\"/css/site.css\"><script src=\"js/app.js?v=2\"></script><a href=\"blog/first.html#top\">x</a><a href=\"https://a.com/css/print.css\">y</a>"),
            ("public/blog/first.html", "<link rel=\"stylesheet\" href=\"/css/site.css\"><a href=\"../index.html\">home</a>"),
            ("public/css/site.css", "@import url(\"print.css\");\n@import 'base.css';\na{background:url(../img/x.png)}"),
            ("public/css/print.css", "a{}"),
            ("public/css/base.css", "a{}"),
            ("public/js/app.js", "document.title = 'x'"),
            ("styles/main.scss", "@use 'vars';\n@use \"sass:math\";\n"),
            ("styles/_vars.scss", "$a: 1;"),
        ],
        &[
            ("public/index.html", "public/css/site.css"),
            ("public/index.html", "public/js/app.js"),
            ("public/index.html", "public/blog/first.html"),
            ("public/blog/first.html", "public/css/site.css"),
            ("public/blog/first.html", "public/index.html"),
            ("public/css/site.css", "public/css/print.css"),
            ("public/css/site.css", "public/css/base.css"),
            ("styles/main.scss", "styles/_vars.scss"),
        ],
    );
}

#[test]
fn rust_crates_by_name_and_two_roots() {
    check(
        &[
            ("core/Cargo.toml", "[package]\nname = \"shop-core\"\n[dependencies]\nlog = { path = \"x\" }\n"),
            ("core/src/lib.rs", "pub struct Total;\n"),
            ("cli/Cargo.toml", "[package]\nname = \"shop\"\n\n[[bin]]\nname = \"other\"\npath = \"src/main.rs\"\n"),
            ("cli/src/lib.rs", "pub mod pay;\npub struct A;\n"),
            ("cli/src/main.rs", "mod args;\nfn main() { shop::pay::go(); core::mem::drop(1) }\n"),
            ("cli/src/pay.rs", "use crate::A;\nuse shop_core::Total;\n"),
            ("cli/src/args.rs", "use crate::Main;\n"),
        ],
        &[
            ("cli/Cargo.toml", "cli/src/main.rs"),
            ("cli/src/lib.rs", "cli/src/pay.rs"),
            ("cli/src/main.rs", "cli/src/args.rs"),
            ("cli/src/main.rs", "cli/src/pay.rs"),
            ("cli/src/pay.rs", "cli/src/lib.rs"),
            ("cli/src/pay.rs", "core/src/lib.rs"),
            ("cli/src/args.rs", "cli/src/main.rs"),
        ],
    );
}
