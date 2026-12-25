// Dump the statements of each document named on stdin into the folder given.
use std::io::BufRead;
use owlmake::io::rdf_graph::Node;
fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let run = move || for doc in std::io::stdin().lock().lines() {
        let doc = std::path::PathBuf::from(doc.unwrap());
        let to = out.join(format!("{}.st", doc.file_name().unwrap().to_string_lossy()));
        let r = std::panic::catch_unwind(|| -> anyhow::Result<String> {
            owlmake::io::reset_anon_counter();
            let common = owlmake::cmd::CommonArgs::default();
            let mut model = owlmake::cmd::take_or_load_no_imports(None, Some(&doc), &common)?;
            let mut s = String::new();
            let esc = |l: &str| l.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t").replace('"', "\\\"");
            let t = |n: &Node| match n {
                Node::Iri(i) => format!("<{i}>"),
                Node::Blank(b) => format!("_:genid{b}"),
                Node::Literal(horned_owl::model::Literal::Simple { literal }) => format!("\"{}\"^^<http://www.w3.org/2001/XMLSchema#string>", esc(literal)),
                Node::Literal(horned_owl::model::Literal::Language { literal, lang }) => format!("\"{}\"@{lang}", esc(literal)),
                Node::Literal(horned_owl::model::Literal::Datatype { literal, datatype_iri }) => format!("\"{}\"^^<{}>", esc(literal), datatype_iri.as_ref()),
            };
            for (a, p, b) in owlmake::io::genid::statements(&model) { s += &format!("{} <{}> {}\n", t(&a), p, t(&b)); }
            Ok(s)
        });
        let s = match r { Ok(Ok(s)) => s, Ok(Err(e)) => format!("ERROR {e:#}\n"), Err(_) => "PANIC\n".into() };
        std::fs::write(to, s).unwrap();
    };
    std::thread::Builder::new().stack_size(1 << 30).spawn(run).unwrap().join().unwrap();
}
