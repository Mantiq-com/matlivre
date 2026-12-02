//! Behaviour that Dynare 7.1 depends on, found while running a Dynare model in MatLivre.
//! Expected values recorded from MATLAB R2023b `-batch`.

use livre_lang::{Interpreter, OutputKind};

/// Writes `files` (paths relative to a fresh folder, `+pkg/name.m` included; `{DIR}` in
/// their text becomes that folder), puts the folder on the search path, runs `src`, and
/// returns the command window text (errors as `Error: ...`). It does not `cd`: the
/// current folder is shared by every test running in parallel.
fn run(tag: &str, files: &[(&str, &str)], src: &str) -> String {
    let dir = std::env::temp_dir().join(format!("matlivre-dynare-compat-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dir_text = dir.display().to_string().replace('\'', "''");
    for (name, text) in files {
        let p = dir.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text.replace("{DIR}", &dir_text)).unwrap();
    }
    std::fs::create_dir_all(dir.join("extra")).unwrap();
    let mut it = Interpreter::new();
    it.set_search_path(vec![dir.clone()]);
    let _ = it.run_source(src);
    let _ = std::fs::remove_dir_all(&dir);
    it.take_outputs()
        .into_iter()
        .filter_map(|o| match o.kind {
            OutputKind::Value { text, .. } => Some(format!("{text}\n")),
            OutputKind::Text(t) => Some(t),
            OutputKind::Error(e) => Some(format!("Error: {e}\n")),
            _ => None,
        })
        .collect()
}

#[test]
fn addpath_inside_a_function_keeps_its_local_functions() {
    // dynare.m calls addpath (through dynare_config) and then its own local functions.
    let f = "function r = withpath()\naddpath(fullfile('{DIR}', 'extra'));\nr = helper(3);\nrmpath(fullfile('{DIR}', 'extra'));\nr = r + helper(1);\nend\nfunction y = helper(x)\ny = 10*x;\nend\n";
    assert_eq!(run("addpath", &[("withpath.m", f)], "disp(withpath())"), "    40\n");
}

#[test]
fn abbreviated_uniform_output_option() {
    let src = "c = cellfun(@(x) 2*x, {1, 2}, 'uni', false); disp(class(c)); disp(c{2})\n\
               c = cellfun(@(x) [x x], {1, 2}, 'Uniform', 0); disp(size(c{1}))\n\
               a = arrayfun(@(x) {x}, 1:3, 'un', 0); disp(class(a{1}))\n\
               s = structfun(@(x) x + 1, struct('a', 1, 'b', 2), 'Uni', false); disp(s.b)";
    assert_eq!(run("uniform", &[], src), "cell\n     4\n     1     2\ncell\n     3\n");
}

#[test]
fn one_letter_is_not_an_option_abbreviation() {
    let src = "try, cellfun(@(x) x, {1}, 'u', 0); disp('taken'), catch, disp('rejected'), end\n\
               try, structfun(@(x) x, struct('a', 1), 'u', 0); disp('taken'), catch, disp('rejected'), end\n\
               disp(class(cellfun(@(x) x, {1}, 'er', @(s, v) 0)))";
    assert_eq!(run("oneletter", &[], src), "rejected\nrejected\ndouble\n");
}

#[test]
fn exist_reports_zero_for_package_members() {
    let files = [("+pk/twice.m", "function r = twice(x)\nr = 2*x;\nend\n")];
    let src = "disp(pk.twice(1)); disp(exist('pk.twice')); disp(exist('pk.twice', 'file')); disp(isempty(which('pk.twice')))";
    assert_eq!(run("exist", &files, src), "     2\n     0\n     0\n   0\n");
}

#[test]
fn arrayfun_char_input_is_not_taken_for_an_option() {
    // A char array right after the function is an input, even if it reads like 'u'.
    assert_eq!(run("charinput", &[], "disp(arrayfun(@(c) double(c), 'u'))"), "   117\n");
}

#[test]
fn package_functions_scripts_and_nested_packages() {
    // Dynare compiles every model into a package: +model/driver.m (a script),
    // +model/dynamic_g1.m, +model/+sparse/..., called as model.driver, feval and handles.
    let files = [
        ("+pk/twice.m", "function r = twice(x)\nr = 2*x;\nend\n"),
        ("+pk/setvalue.m", "pk_script_value = 42;\n"),
        ("+pk/+sub/deep.m", "function r = deep()\nr = 'deep';\nend\n"),
    ];
    let src = "disp(pk.twice(21))\n\
               pk.setvalue; disp(pk_script_value)\n\
               evalin('base', 'pk.setvalue'); disp(pk_script_value)\n\
               disp(pk.sub.deep())\n\
               disp(feval('pk.twice', 5))\n\
               h = str2func('pk.twice'); disp(h(4))";
    assert_eq!(run("packages", &files, src), "    42\n    42\n    42\ndeep\n    10\n     8\n");
}

#[test]
fn save_sees_global_variables_of_the_workspace() {
    // Dynare's generated driver saves its global results (oo_, M_, options_).
    let src = "global gsave\ngsave = [1 2 3];\nf = [tempname '.mat'];\nsave(f, 'gsave');\nclear global gsave\nz = load(f); disp(z.gsave)\ndelete(f)";
    assert_eq!(run("globals", &[], src), "     1     2     3\n");
}

#[cfg(windows)]
#[test]
fn system_passes_a_quoted_program_path_to_cmd() {
    // Dynare runs "C:\dynare\...\dynare-preprocessor" with system().
    let src = "[st, out] = system('\"C:\\Windows\\System32\\cmd.exe\" /c echo quoted ok'); disp(st); disp(strtrim(out))";
    // Another test may `cd` the process into a folder it then deletes, and cmd.exe cannot
    // start there ("The current directory is invalid."): try again in that case.
    let mut out = run("system", &[], src);
    for _ in 0..20 {
        if !out.contains("current directory is invalid") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        out = run("system", &[], src);
    }
    assert_eq!(out, "     0\nquoted ok\n");
}
