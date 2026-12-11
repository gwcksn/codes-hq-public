//! `--demo`: a throwaway git repository for the "bakery" desk, with staged
//! and unstaged changes like `design/enhancements/previews/E1Changes.png`, so
//! Changes and Files have something to show. Made-up code only.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const FORM_BEFORE: &str = r#"import { useState } from "react";
import { saveCompany } from "../api/companies";
import type { Company } from "../types";

// First step of the company setup.
type Props = { company: Company; onDone: (id: number) => void };

export function CompanyForm({ company, onDone }: Props) {
  const [draft, setDraft] = useState(company);

  async function submit() {
    const name = draft.name.trim();
    if (name.length < 3) return;
    onDone(await saveCompany({ ...draft, name }));
  }

  return (
    <form onSubmit={submit}>
      <label htmlFor="name">Company name</label>
      <input
        id="name"
        value={draft.name}
        maxLength={80}
        onChange={(e) => setDraft({ ...draft, name: e.target.value })}
      />
      <footer>
        <button type="submit">Save company</button>
      </footer>
    </form>
  );
}
"#;

const FORM_AFTER: &str = r#"import { useState } from "react";
import { saveCompany } from "../api/companies";
import type { Company } from "../types";
import { Spinner } from "../ui/Spinner";

// First step of the company setup.
type Props = { company: Company; onDone: (id: number) => void };

export function CompanyForm({ company, onDone }: Props) {
  const [draft, setDraft] = useState(company);
  const [saving, setSaving] = useState(false);

  async function submit() {
    if (saving) return;
    const name = draft.name.trim();
    if (name.length < 3) return;
    setSaving(true);
    try { onDone(await saveCompany({ ...draft, name })); }
    finally { setSaving(false); }
  }

  return (
    <form onSubmit={submit}>
      <label htmlFor="name">Company name</label>
      <input
        id="name"
        value={draft.name}
        maxLength={80}
        onChange={(e) => setDraft({ ...draft, name: e.target.value })}
      />
      <footer>
        <button type="submit" disabled={saving}>
          {saving ? <Spinner label="Saving" /> : "Save company"}
        </button>
      </footer>
    </form>
  );
}
"#;

const COMPANIES: &str = r#"import { http } from "./http";
import type { Company } from "../types";

export async function saveCompany(c: Company): Promise<number> {
  const res = await http.post("/companies", c);
  return res.id;
}
"#;

fn git(dir: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=Demo", "-c", "user.email=demo@example.com", "-c", "commit.gpgsign=false"])
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn write(dir: &Path, path: &str, text: &str) {
    let f = dir.join(path);
    if let Some(p) = f.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let _ = std::fs::write(f, text);
}

/// Makes the repository at `dir` and returns it, or `None` if git is missing.
pub fn seed(dir: &Path) -> Option<PathBuf> {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).ok()?;
    if !git(dir, &["init", "-q", "-b", "main"]) {
        return None;
    }
    write(dir, "README.md", "# Bakery\n\nOrders and company setup for a small bakery.\n");
    write(dir, "package.json", "{\n  \"name\": \"bakery\",\n  \"private\": true\n}\n");
    write(dir, "index.html", "<!doctype html>\n<div id=\"root\"></div>\n");
    write(dir, "src/types.ts", "export type Company = { id?: number; name: string };\n");
    write(dir, "src/api/http.ts", "export const http = { post: async (_: string, b: unknown) => ({ id: 1, b }) };\n");
    write(dir, "src/api/companies.ts", COMPANIES);
    write(dir, "src/setup/CompanyForm.tsx", FORM_BEFORE);
    write(dir, "src/setup/steps.ts", "export const steps = [\"company\", \"menu\", \"done\"];\n");
    write(dir, "src/ui/Button.tsx", "export const Button = (p: { label: string }) => <button>{p.label}</button>;\n");
    write(dir, ".env", "MAIL_HOST=smtp.example.com\n");
    if !git(dir, &["add", "-A"]) || !git(dir, &["commit", "-q", "-m", "First version"]) {
        return None;
    }
    // Staged: the form and a new spinner.
    write(dir, "src/setup/CompanyForm.tsx", FORM_AFTER);
    write(dir, "src/ui/Spinner.tsx", "export const Spinner = (p: { label: string }) => (\n  <span role=\"status\">{p.label}…</span>\n);\n");
    git(dir, &["add", "src/setup/CompanyForm.tsx", "src/ui/Spinner.tsx"]);
    // Not staged: an API change, a test, and secrets in .env.
    write(dir, "src/api/companies.ts", &COMPANIES.replace("return res.id;", "if (!res.id) throw new Error(\"No id\");\n  return res.id;"));
    write(dir, "src/setup/CompanyForm.test.tsx", "import { CompanyForm } from \"./CompanyForm\";\n\ntest(\"saves once\", () => {\n  expect(CompanyForm).toBeDefined();\n});\n");
    write(dir, ".env", "MAIL_HOST=smtp.example.com\nMAIL_API_KEY=demo-not-a-real-key\nDB_PASSWORD=demo-not-a-real-password\n");
    Some(dir.to_path_buf())
}
