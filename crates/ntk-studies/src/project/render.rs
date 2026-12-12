use super::*;
use std::fmt::Write as _;

fn html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
fn tex(s: &str) -> String {
    let mut result = String::new();
    for c in s.chars() {
        match c {
            '\\' => result.push_str("\\textbackslash{}"),
            '&' | '%' | '$' | '#' | '_' | '{' | '}' => {
                result.push('\\');
                result.push(c);
            }
            '^' => result.push_str("\\textasciicircum{}"),
            '~' => result.push_str("\\textasciitilde{}"),
            _ if c.is_control() => result.push(' '),
            _ => result.push(c),
        }
    }
    result
}

fn fields(v: &Value, key: &str, out: &mut Vec<(String, String)>) {
    match v {
        Value::Array(rows) => {
            for (i, child) in rows.iter().enumerate() {
                fields(child, &format!("{key}/{i}"), out);
            }
        }
        Value::Object(obj) => {
            for (k, child) in obj {
                fields(
                    child,
                    &format!("{key}/{}", k.replace('~', "~0").replace('/', "~1")),
                    out,
                );
            }
        }
        Value::Number(_) | Value::Bool(_) => out.push((key.to_owned(), v.to_string())),
        _ => (),
    }
}

fn wrap(s: &str) -> Vec<String> {
    let mut lines = vec![];
    for line in s.lines() {
        let mut current = String::new();
        for c in line.chars() {
            if current.len() >= 88 {
                lines.push(current);
                current = String::new();
            }
            current.push(if c.is_ascii_graphic() {
                c
            } else if c.is_ascii() {
                ' '
            } else {
                '?'
            });
        }
        lines.push(current);
    }
    lines
}

fn pdf(text: &str, chart: &[[f64; 2]]) -> Vec<u8> {
    let lines = wrap(text);
    let mut objects = vec![
        String::new(),
        String::new(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>".to_owned(),
    ];
    let mut pages = String::new();
    for (i, page) in lines.chunks(37).enumerate() {
        let mut content = "BT /F1 9 Tf 42 752 Td 13 TL\n".to_owned();
        for line in page {
            let escaped = line
                .replace('\\', "\\\\")
                .replace('(', "\\(")
                .replace(')', "\\)");
            writeln!(content, "({escaped}) Tj T*").unwrap();
        }
        content.push_str("ET\n");
        if i == 0 && !chart.is_empty() {
            content.push_str("0.12 0.4 0.47 rg 0.65 G 42 55 510 155 re S\n");
            for [x, y] in chart {
                writeln!(
                    content,
                    "{:.2} {:.2} 2 2 re f",
                    42. + x * 508.,
                    55. + y * 153.
                )
                .unwrap();
            }
        }
        let id = objects.len() + 1;
        write!(pages, "{id} 0 R ").unwrap();
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",id+1));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ));
    }
    objects[0] = "<< /Type /Catalog /Pages 2 0 R >>".to_owned();
    objects[1] = format!(
        "<< /Type /Pages /Kids [{pages}] /Count {} >>",
        (objects.len() - 3) / 2
    );
    let mut file = "%PDF-1.4\n".to_owned();
    let mut offsets = vec![];
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(file.len());
        writeln!(file, "{} 0 obj\n{obj}\nendobj", i + 1).unwrap();
    }
    let start = file.len();
    let size = objects.len() + 1;
    writeln!(file, "xref\n0 {size}\n0000000000 65535 f ").unwrap();
    for offset in offsets {
        writeln!(file, "{offset:010} 00000 n ").unwrap();
    }
    writeln!(
        file,
        "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF"
    )
    .unwrap();
    file.into_bytes()
}

/// Unit-square plotting coordinates. Scale first to avoid subtracting extreme endpoints.
pub fn normalized(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out = vec![[0.; 2]; points.len()];
    for j in 0..2 {
        let scale = points
            .iter()
            .map(|p| p[j].abs())
            .fold(f64::MIN_POSITIVE, f64::max);
        let lo = points
            .iter()
            .map(|p| p[j] / scale)
            .fold(f64::INFINITY, f64::min);
        let hi = points
            .iter()
            .map(|p| p[j] / scale)
            .fold(f64::NEG_INFINITY, f64::max);
        for (q, p) in out.iter_mut().zip(points) {
            q[j] = if hi == lo {
                0.5
            } else {
                (p[j] / scale - lo) / (hi - lo)
            };
        }
    }
    out
}

pub(super) fn write(record: &Value, dir: &Path) -> Result<BTreeMap<String, String>> {
    let mut hashes = BTreeMap::new();
    let mut save = |name: &str, bytes: &[u8]| -> Result<()> {
        atomic_write(&dir.join(name), bytes)?;
        hashes.insert(name.to_owned(), sha(bytes));
        Ok(())
    };
    save("report.json", &serde_json::to_vec_pretty(record)?)?;
    let mut rows = vec![];
    fields(record, "", &mut rows);
    let mut csv = csv::Writer::from_writer(vec![]);
    csv.write_record(["field", "value"])?;
    for (k, v) in &rows {
        csv.write_record([k, v])?;
    }
    save("report.csv", &csv.into_inner()?)?;
    let hardware = &record["hardware"];
    let result = &record["result"];
    let mut charts = series(result, &record["study"]);
    let mut fallback = vec![];
    if let Some(nodes) = record["study"]["nodes"].as_array() {
        fallback.extend(
            nodes
                .iter()
                .filter_map(|row| Some([row[0].as_f64()?, row[1].as_f64()?])),
        );
    }
    if charts.is_empty() && !fallback.is_empty() {
        charts.push(("Input nodes".into(), fallback));
    }
    let mut plot = vec![];
    let mut label = "No numeric series".to_owned();
    if let Some((name, points)) = charts.first() {
        let range = |i: usize| {
            points
                .iter()
                .map(|p| p[i])
                .fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], x| {
                    [a.min(x), b.max(x)]
                })
        };
        label = format!("{name}    x {:?}    y {:?}", range(0), range(1));
        plot = normalized(points)
            .into_iter()
            .step_by(points.len().div_ceil(1000).max(1))
            .collect();
    }
    let mut svg = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 620 228" role="img"><rect width="620" height="228" fill="white"/><path d="M25 25V202H600" fill="none" stroke="gray"/>"#,
    );
    for [x, y] in &plot {
        write!(
            svg,
            r##"<circle cx="{:.2}" cy="{:.2}" r="2" fill="#006768"/>"##,
            25. + x * 575.,
            202. - y * 177.
        )
        .unwrap();
    }
    svg.push_str("</svg>");
    save("plot.svg", svg.as_bytes())?;
    let title = record["title"].as_str().unwrap_or_default();
    let mut text=format!("Numerical Toolkit {}\n{}\nStudy {}\nHardware {} {} ({} workers)\nCompleted {}    Wall time {:.6} seconds\nFormula {}\nLimitations {}\nPlot {}\n",
        record["version"].as_str().unwrap_or_default(),title,record["study"]["kind"].as_str().unwrap_or_default(),hardware["os"].as_str().unwrap_or_default(),hardware["arch"].as_str().unwrap_or_default(),hardware["available_threads"],record["complete"],
        record["wall_seconds"].as_f64().unwrap_or_default(),record["formula"].as_str().unwrap_or_default(),record["limitations"].as_str().unwrap_or_default(),label);
    text.push_str("\nSelected results and errors\n");
    let mut metrics = rows
        .iter()
        .filter(|(k, _)| k.starts_with("/result/"))
        .collect::<Vec<_>>();
    metrics.sort_by_key(|(k, _)| k.matches('/').count());
    for (key, value) in metrics.into_iter().take(24) {
        writeln!(text, "{key} = {value}").unwrap();
    }
    text.push_str("\nParameters and method\n");
    let json = serde_json::to_string_pretty(&record["study"])?;
    text.extend(json.chars().take(2400));
    text.push_str("\nSee report.json and report.csv for all parameters and results.\n");
    save("report.pdf", &pdf(&text, &plot))?;
    let escaped = html(&text);
    let page=format!("<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>{}</title><style>body{{max-width:860px;margin:3rem auto;font:16px sans-serif;color:#142936}}pre{{white-space:pre-wrap;overflow-wrap:anywhere}}h1{{color:#006768}}</style><h1>{}</h1><p>{}</p>{svg}<pre>{escaped}</pre><a href=\"report.json\">Full numerical record</a></html>",html(title),html(title),html(&label));
    save("report.html", page.as_bytes())?;
    let md=format!("# NTK experiment\n\n![Numerical series](plot.svg)\n\n<pre>{escaped}</pre>\n\n[JSON](report.json) · [CSV](report.csv)\n");
    save("report.md", md.as_bytes())?;
    let mut latex = String::from(
        "\\documentclass{article}\n\\begin{document}\n\\small\\ttfamily\\raggedright\n",
    );
    for line in text.lines() {
        writeln!(latex, "{}\\par", tex(line)).unwrap();
    }
    latex.push_str("\\begin{picture}(320,100)\n");
    for [x, y] in plot {
        writeln!(
            latex,
            "\\put({:.2},{:.2}){{\\circle*{{2}}}}",
            320. * x,
            100. * y
        )
        .unwrap();
    }
    latex.push_str("\\end{picture}\n\\end{document}\n");
    save("report.tex", latex.as_bytes())?;
    Ok(hashes)
}
