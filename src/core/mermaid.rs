use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowDir {
    TD,
    LR,
    RL,
    BT,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeShape {
    Rect,       // [text]
    Rounded,    // (text)
    Stadium,    // ([text])
    Diamond,    // {text}
    Circle,     // ((text))
    Database,   // [(text)]
    Subroutine, // [[text]]
    StartEnd,   // [*] in stateDiagram
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeStyle {
    SolidArrow,
    DashedArrow,
    ThickArrow,
    SolidLine,
    BiArrow,
}

#[derive(Debug, Clone)]
pub struct FlowNode {
    pub id: String,
    pub label: String,
    pub shape: NodeShape,
    pub subgraph: Option<String>,
    pub layer: usize,
    pub order: usize,
}

#[derive(Debug, Clone)]
pub struct FlowEdge {
    pub from: String,
    pub to: String,
    pub label: Option<String>,
    pub style: EdgeStyle,
}

#[derive(Debug, Clone)]
pub struct FlowchartDiagram {
    pub dir: FlowDir,
    pub nodes: Vec<FlowNode>,
    pub edges: Vec<FlowEdge>,
    pub subgraphs: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct SeqParticipant {
    pub id: String,
    pub label: String,
    pub is_actor: bool,
}

#[derive(Debug, Clone)]
pub struct SeqMessage {
    pub from: String,
    pub to: String,
    pub label: String,
    pub dashed: bool,
    pub is_note: bool,
}

#[derive(Debug, Clone)]
pub struct SequenceDiagram {
    pub participants: Vec<SeqParticipant>,
    pub messages: Vec<SeqMessage>,
}

#[derive(Debug, Clone)]
pub struct ClassBox {
    pub name: String,
    pub attributes: Vec<String>,
    pub methods: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ClassRelation {
    pub from: String,
    pub to: String,
    pub kind: String,
    pub label: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ClassDiagram {
    pub classes: Vec<ClassBox>,
    pub relations: Vec<ClassRelation>,
}

#[derive(Debug, Clone)]
pub struct PieSlice {
    pub label: String,
    pub value: f64,
}

#[derive(Debug, Clone)]
pub struct PieDiagram {
    pub title: String,
    pub slices: Vec<PieSlice>,
}

#[derive(Debug, Clone)]
pub enum MermaidDiagram {
    Flowchart(FlowchartDiagram),
    Sequence(SequenceDiagram),
    Class(ClassDiagram),
    Pie(PieDiagram),
    Unsupported { header: String, raw: String },
}

pub fn looks_like_mermaid(text: &str) -> bool {
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("%%") {
            continue;
        }
        let low = t.to_ascii_lowercase();
        return low.starts_with("flowchart")
            || low.starts_with("graph ")
            || low == "graph"
            || low.starts_with("sequencediagram")
            || low.starts_with("statediagram")
            || low.starts_with("classdiagram")
            || low.starts_with("erdiagram")
            || low.starts_with("pie");
    }
    false
}

pub fn parse_mermaid(src: &str) -> MermaidDiagram {
    let lines: Vec<&str> = src
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with("%%"))
        .collect();

    let Some(&first) = lines.first() else {
        return MermaidDiagram::Unsupported {
            header: "(empty)".to_string(),
            raw: src.to_string(),
        };
    };

    let low = first.to_ascii_lowercase();
    if low.starts_with("flowchart") || low.starts_with("graph") {
        return MermaidDiagram::Flowchart(parse_flowchart(&lines));
    }
    if low.starts_with("sequencediagram") {
        return MermaidDiagram::Sequence(parse_sequence(&lines[1..]));
    }
    if low.starts_with("statediagram") {
        return MermaidDiagram::Flowchart(parse_state_as_flowchart(&lines[1..]));
    }
    if low.starts_with("classdiagram") {
        return MermaidDiagram::Class(parse_class_diagram(&lines[1..]));
    }
    if low.starts_with("erdiagram") {
        return MermaidDiagram::Class(parse_er_as_class_diagram(&lines[1..]));
    }
    if low.starts_with("pie") {
        return MermaidDiagram::Pie(parse_pie(&lines));
    }

    MermaidDiagram::Unsupported {
        header: first.to_string(),
        raw: src.to_string(),
    }
}

// ---- Flowchart / Graph Parser & Layered Topological Layout ----

fn parse_flowchart(lines: &[&str]) -> FlowchartDiagram {
    let header_parts: Vec<&str> = lines[0].split_whitespace().collect();
    let dir = match header_parts.get(1).map(|s| s.to_ascii_uppercase()).as_deref() {
        Some("LR") => FlowDir::LR,
        Some("RL") => FlowDir::RL,
        Some("BT") => FlowDir::BT,
        _ => FlowDir::TD,
    };

    let mut nodes: Vec<FlowNode> = Vec::new();
    let mut node_idx: HashMap<String, usize> = HashMap::new();
    let mut edges: Vec<FlowEdge> = Vec::new();
    let mut subgraphs: Vec<String> = Vec::new();
    let mut current_subgraph: Option<String> = None;

    for &raw_line in &lines[1..] {
        // Strip trailing semicolons and skip style/classDef lines
        let line = raw_line.trim_end_matches(';').trim();
        let low = line.to_ascii_lowercase();
        if line.is_empty()
            || low.starts_with("style ")
            || low.starts_with("classdef ")
            || low.starts_with("class ")
            || low.starts_with("linkstyle ")
            || low.starts_with("click ")
        {
            continue;
        }
        if low.starts_with("subgraph ") {
            let sg_name = line[9..].trim().trim_matches('"').to_string();
            if !sg_name.is_empty() && !subgraphs.contains(&sg_name) {
                subgraphs.push(sg_name.clone());
            }
            current_subgraph = Some(sg_name);
            continue;
        }
        if low == "end" {
            current_subgraph = None;
            continue;
        }

        // Parse chained edges on one line: A[Start] --> B{Cond} -->|Yes| C[Done]
        let mut cursor = line;
        let mut prev_node_id: Option<String> = None;
        let mut guard = 0usize;

        while !cursor.is_empty() && guard < 32 {
            guard += 1;
            if let Some((edge_style, edge_label, before, after)) = split_first_edge(cursor) {
                let left_id = if !before.trim().is_empty() {
                    Some(register_node_expr(
                        before.trim(),
                        &mut nodes,
                        &mut node_idx,
                        current_subgraph.as_deref(),
                    ))
                } else {
                    prev_node_id.clone()
                };

                // Look ahead for the next edge in `after` so we isolate the immediate right node
                let (right_expr, rest) = if let Some((_, _, next_before, _)) = split_first_edge(after) {
                    let cut = next_before.len();
                    (&after[..cut], &after[cut..])
                } else {
                    (after, "")
                };

                let right_id = if !right_expr.trim().is_empty() {
                    Some(register_node_expr(
                        right_expr.trim(),
                        &mut nodes,
                        &mut node_idx,
                        current_subgraph.as_deref(),
                    ))
                } else {
                    None
                };

                if let (Some(f), Some(t)) = (left_id, right_id.clone()) {
                    edges.push(FlowEdge {
                        from: f,
                        to: t,
                        label: edge_label,
                        style: edge_style,
                    });
                }
                prev_node_id = right_id;
                cursor = rest.trim();
            } else {
                if prev_node_id.is_none() {
                    let _ = register_node_expr(
                        cursor,
                        &mut nodes,
                        &mut node_idx,
                        current_subgraph.as_deref(),
                    );
                }
                break;
            }
        }
    }

    assign_flowchart_layers(&mut nodes, &edges);

    FlowchartDiagram {
        dir,
        nodes,
        edges,
        subgraphs,
    }
}

fn split_first_edge(s: &str) -> Option<(EdgeStyle, Option<String>, &str, &str)> {
    // Check labeled inline syntax first: `-- label -->`, `-. label .->`, `== label ==>`
    let patterns: &[(&str, EdgeStyle)] = &[
        ("<-->", EdgeStyle::BiArrow),
        ("-.->", EdgeStyle::DashedArrow),
        ("==>", EdgeStyle::ThickArrow),
        ("-->", EdgeStyle::SolidArrow),
        ("---", EdgeStyle::SolidLine),
        ("->", EdgeStyle::SolidArrow),
    ];

    let mut best: Option<(usize, usize, EdgeStyle)> = None;
    // Ignore arrow symbols inside brackets/quotes
    let bytes = s.as_bytes();
    let mut depth_sq = 0i32;
    let mut depth_par = 0i32;
    let mut depth_cur = 0i32;
    let mut in_quote = false;

    for i in 0..bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            in_quote = !in_quote;
            continue;
        }
        if in_quote {
            continue;
        }
        match b {
            b'[' => depth_sq += 1,
            b']' => depth_sq = (depth_sq - 1).max(0),
            b'(' => depth_par += 1,
            b')' => depth_par = (depth_par - 1).max(0),
            b'{' => depth_cur += 1,
            b'}' => depth_cur = (depth_cur - 1).max(0),
            _ => {}
        }
        if depth_sq > 0 || depth_par > 0 || depth_cur > 0 {
            continue;
        }

        // Check `-- text -->` style
        if s[i..].starts_with("-- ") {
            if let Some(end_rel) = s[i + 3..].find("-->") {
                let lbl = s[i + 3..i + 3 + end_rel].trim().to_string();
                let before = &s[..i];
                let after = &s[i + 3 + end_rel + 3..];
                return Some((
                    EdgeStyle::SolidArrow,
                    if lbl.is_empty() { None } else { Some(lbl) },
                    before,
                    after,
                ));
            }
        }
        if s[i..].starts_with("-. ") {
            if let Some(end_rel) = s[i + 3..].find(".->") {
                let lbl = s[i + 3..i + 3 + end_rel].trim().to_string();
                return Some((
                    EdgeStyle::DashedArrow,
                    if lbl.is_empty() { None } else { Some(lbl) },
                    &s[..i],
                    &s[i + 3 + end_rel + 3..],
                ));
            }
        }

        for &(pat, style) in patterns {
            if s[i..].starts_with(pat) {
                best = Some((i, pat.len(), style));
                break;
            }
        }
        if best.is_some() {
            break;
        }
    }

    let (idx, len, style) = best?;
    let before = &s[..idx];
    let mut after = s[idx + len..].trim_start();
    let mut label = None;

    // Parse `|label|` right after arrow
    if let Some(stripped) = after.strip_prefix('|') {
        if let Some(end_pipe) = stripped.find('|') {
            let lbl = stripped[..end_pipe].trim().trim_matches('"').to_string();
            if !lbl.is_empty() {
                label = Some(lbl);
            }
            after = stripped[end_pipe + 1..].trim_start();
        }
    }

    Some((style, label, before, after))
}

fn register_node_expr(
    expr: &str,
    nodes: &mut Vec<FlowNode>,
    node_idx: &mut HashMap<String, usize>,
    subgraph: Option<&str>,
) -> String {
    let trimmed = expr.trim();
    // Strip optional `:::className`
    let clean = trimmed.split(":::").next().unwrap_or(trimmed).trim();
    let (id, label_opt, shape) = parse_node_shape(clean);

    if let Some(&idx) = node_idx.get(&id) {
        if let Some(lbl) = label_opt {
            nodes[idx].label = lbl;
            nodes[idx].shape = shape;
        }
        if nodes[idx].subgraph.is_none() && subgraph.is_some() {
            nodes[idx].subgraph = subgraph.map(|s| s.to_string());
        }
        return id;
    }

    let label = label_opt.unwrap_or_else(|| id.clone());
    let idx = nodes.len();
    nodes.push(FlowNode {
        id: id.clone(),
        label,
        shape,
        subgraph: subgraph.map(|s| s.to_string()),
        layer: 0,
        order: idx,
    });
    node_idx.insert(id.clone(), idx);
    id
}

fn parse_node_shape(s: &str) -> (String, Option<String>, NodeShape) {
    let delimiters: &[(&str, &str, NodeShape)] = &[
        ("([", "])", NodeShape::Stadium),
        ("[(", ")]", NodeShape::Database),
        ("((", "))", NodeShape::Circle),
        ("[[", "]]", NodeShape::Subroutine),
        ("[", "]", NodeShape::Rect),
        ("(", ")", NodeShape::Rounded),
        ("{", "}", NodeShape::Diamond),
    ];

    for &(open, close, shape) in delimiters {
        if let Some(pos) = s.find(open) {
            let id = s[..pos].trim();
            if !id.is_empty() && s.ends_with(close) && s.len() >= pos + open.len() + close.len() {
                let inner = &s[pos + open.len()..s.len() - close.len()];
                let clean_lbl = inner
                    .trim()
                    .trim_matches('"')
                    .replace("<br/>", "\n")
                    .replace("<br>", "\n");
                return (id.to_string(), Some(clean_lbl), shape);
            }
        }
    }
    (s.trim().to_string(), None, NodeShape::Rect)
}

fn assign_flowchart_layers(nodes: &mut [FlowNode], edges: &[FlowEdge]) {
    if nodes.is_empty() {
        return;
    }
    let id_to_idx: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();

    let n = nodes.len();
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut indeg: Vec<usize> = vec![0; n];

    for e in edges {
        if let (Some(&u), Some(&v)) = (id_to_idx.get(e.from.as_str()), id_to_idx.get(e.to.as_str())) {
            if u != v {
                adj[u].push(v);
                indeg[v] += 1;
            }
        }
    }

    let mut q: VecDeque<usize> = VecDeque::new();
    let mut layer = vec![0usize; n];
    for i in 0..n {
        if indeg[i] == 0 {
            q.push_back(i);
        }
    }
    if q.is_empty() {
        q.push_back(0);
    }

    let mut visited = HashSet::new();
    let mut relax_guard = 0usize;
    while let Some(u) = q.pop_front() {
        visited.insert(u);
        for &v in &adj[u] {
            if layer[v] <= layer[u] && relax_guard < n * n + 64 {
                layer[v] = layer[u] + 1;
                relax_guard += 1;
                if !visited.contains(&v) {
                    q.push_back(v);
                }
            }
            if indeg[v] > 0 {
                indeg[v] -= 1;
                if indeg[v] == 0 {
                    q.push_back(v);
                }
            }
        }
    }

    // Group order inside each layer
    let mut layer_counts: HashMap<usize, usize> = HashMap::new();
    for (i, node) in nodes.iter_mut().enumerate() {
        let l = layer[i];
        let ord = *layer_counts.entry(l).or_insert(0);
        *layer_counts.get_mut(&l).unwrap() += 1;
        node.layer = l;
        node.order = ord;
    }
}

// ---- State Diagram -> Flowchart Reuse ----

fn parse_state_as_flowchart(lines: &[&str]) -> FlowchartDiagram {
    let mut nodes: Vec<FlowNode> = Vec::new();
    let mut node_idx: HashMap<String, usize> = HashMap::new();
    let mut edges: Vec<FlowEdge> = Vec::new();
    let mut end_counter = 0usize;

    let ensure_state = |raw_id: &str,
                        is_target: bool,
                        nodes: &mut Vec<FlowNode>,
                        node_idx: &mut HashMap<String, usize>,
                        end_counter: &mut usize|
     -> String {
        let id = raw_id.trim();
        if id == "[*]" {
            let key = if is_target {
                *end_counter += 1;
                format!("__end_{}", *end_counter)
            } else {
                "__start".to_string()
            };
            if !node_idx.contains_key(&key) {
                let idx = nodes.len();
                nodes.push(FlowNode {
                    id: key.clone(),
                    label: String::new(),
                    shape: NodeShape::StartEnd,
                    subgraph: None,
                    layer: 0,
                    order: idx,
                });
                node_idx.insert(key.clone(), idx);
            }
            return key;
        }
        if !node_idx.contains_key(id) {
            let idx = nodes.len();
            nodes.push(FlowNode {
                id: id.to_string(),
                label: id.to_string(),
                shape: NodeShape::Rounded,
                subgraph: None,
                layer: 0,
                order: idx,
            });
            node_idx.insert(id.to_string(), idx);
        }
        id.to_string()
    };

    for &line in lines {
        if let Some(pos) = line.find("-->") {
            let left = line[..pos].trim();
            let right_full = line[pos + 3..].trim();
            let (right, lbl) = if let Some(col) = right_full.find(':') {
                (
                    right_full[..col].trim(),
                    Some(right_full[col + 1..].trim().to_string()),
                )
            } else {
                (right_full, None)
            };
            let f = ensure_state(left, false, &mut nodes, &mut node_idx, &mut end_counter);
            let t = ensure_state(right, true, &mut nodes, &mut node_idx, &mut end_counter);
            edges.push(FlowEdge {
                from: f,
                to: t,
                label: lbl,
                style: EdgeStyle::SolidArrow,
            });
        } else if line.to_ascii_lowercase().starts_with("state ") {
            // `state "Description" as S1`
            if let Some(as_pos) = line.find(" as ") {
                let desc = line[6..as_pos].trim().trim_matches('"').to_string();
                let id = line[as_pos + 4..].trim().to_string();
                let key = ensure_state(&id, false, &mut nodes, &mut node_idx, &mut end_counter);
                if let Some(&idx) = node_idx.get(&key) {
                    nodes[idx].label = desc;
                }
            }
        }
    }

    assign_flowchart_layers(&mut nodes, &edges);
    FlowchartDiagram {
        dir: FlowDir::TD,
        nodes,
        edges,
        subgraphs: Vec::new(),
    }
}

// ---- Sequence Diagram Parser ----

fn parse_sequence(lines: &[&str]) -> SequenceDiagram {
    let mut participants: Vec<SeqParticipant> = Vec::new();
    let mut p_set: HashSet<String> = HashSet::new();
    let mut messages: Vec<SeqMessage> = Vec::new();

    let mut ensure_part = |id: &str, label: Option<&str>, is_actor: bool| {
        let clean = id.trim().to_string();
        if clean.is_empty() {
            return;
        }
        if !p_set.contains(&clean) {
            p_set.insert(clean.clone());
            participants.push(SeqParticipant {
                id: clean.clone(),
                label: label.unwrap_or(&clean).trim().to_string(),
                is_actor,
            });
        } else if let Some(lbl) = label {
            if let Some(p) = participants.iter_mut().find(|x| x.id == clean) {
                p.label = lbl.trim().to_string();
                p.is_actor = is_actor;
            }
        }
    };

    for &line in lines {
        let low = line.to_ascii_lowercase();
        if low.starts_with("participant ") || low.starts_with("actor ") {
            let is_actor = low.starts_with("actor ");
            let rest = if is_actor { &line[6..] } else { &line[12..] };
            if let Some(as_pos) = rest.find(" as ") {
                ensure_part(&rest[..as_pos], Some(&rest[as_pos + 4..]), is_actor);
            } else {
                ensure_part(rest, None, is_actor);
            }
            continue;
        }
        if low.starts_with("note ") {
            if let Some(col) = line.find(':') {
                let target_part = line[5..col]
                    .trim()
                    .trim_start_matches("over ")
                    .trim_start_matches("right of ")
                    .trim_start_matches("left of ")
                    .split(',')
                    .next()
                    .unwrap_or("")
                    .trim();
                ensure_part(target_part, None, false);
                messages.push(SeqMessage {
                    from: target_part.to_string(),
                    to: target_part.to_string(),
                    label: line[col + 1..].trim().to_string(),
                    dashed: false,
                    is_note: true,
                });
            }
            continue;
        }

        let arrow_tokens = [("-->>", true), ("->>", false), ("-->", true), ("->", false), ("--x", true), ("-x", false)];
        for &(tok, dashed) in &arrow_tokens {
            if let Some(pos) = line.find(tok) {
                let from = line[..pos].trim();
                let after = &line[pos + tok.len()..];
                let (to_raw, msg) = if let Some(col) = after.find(':') {
                    (after[..col].trim(), after[col + 1..].trim().to_string())
                } else {
                    (after.trim(), String::new())
                };
                let to = to_raw.trim_start_matches('+').trim_start_matches('-').trim();
                ensure_part(from, None, false);
                ensure_part(to, None, false);
                messages.push(SeqMessage {
                    from: from.to_string(),
                    to: to.to_string(),
                    label: msg,
                    dashed,
                    is_note: false,
                });
                break;
            }
        }
    }

    SequenceDiagram {
        participants,
        messages,
    }
}

// ---- Class & ER Diagram Parser ----

fn parse_class_diagram(lines: &[&str]) -> ClassDiagram {
    let mut classes: Vec<ClassBox> = Vec::new();
    let mut idx_map: HashMap<String, usize> = HashMap::new();
    let mut relations: Vec<ClassRelation> = Vec::new();
    let mut open_class: Option<usize> = None;

    let ensure_class = |name: &str, classes: &mut Vec<ClassBox>, idx_map: &mut HashMap<String, usize>| -> usize {
        let clean = name.trim().trim_matches('"').to_string();
        if let Some(&i) = idx_map.get(&clean) {
            return i;
        }
        let i = classes.len();
        classes.push(ClassBox {
            name: clean.clone(),
            attributes: Vec::new(),
            methods: Vec::new(),
        });
        idx_map.insert(clean, i);
        i
    };

    for &line in lines {
        if let Some(ci) = open_class {
            if line == "}" {
                open_class = None;
            } else if line.contains('(') {
                classes[ci].methods.push(line.to_string());
            } else {
                classes[ci].attributes.push(line.to_string());
            }
            continue;
        }

        if line.starts_with("class ") {
            let rest = line[6..].trim();
            if let Some(brace) = rest.find('{') {
                let cname = rest[..brace].trim();
                let ci = ensure_class(cname, &mut classes, &mut idx_map);
                if !rest.contains('}') {
                    open_class = Some(ci);
                }
            } else {
                ensure_class(rest, &mut classes, &mut idx_map);
            }
            continue;
        }

        let rel_ops = ["<|--", "--|>", "*--", "o--", "-->", "..>", "--"];
        let mut matched = false;
        for &op in &rel_ops {
            if let Some(pos) = line.find(op) {
                let left = line[..pos].trim();
                let right_full = line[pos + op.len()..].trim();
                let (right, lbl) = if let Some(col) = right_full.find(':') {
                    (right_full[..col].trim(), Some(right_full[col + 1..].trim().to_string()))
                } else {
                    (right_full, None)
                };
                if !left.is_empty() && !right.is_empty() {
                    ensure_class(left, &mut classes, &mut idx_map);
                    ensure_class(right, &mut classes, &mut idx_map);
                    relations.push(ClassRelation {
                        from: left.to_string(),
                        to: right.to_string(),
                        kind: op.to_string(),
                        label: lbl,
                    });
                    matched = true;
                }
                break;
            }
        }
        if !matched {
            if let Some(col) = line.find(':') {
                let cname = line[..col].trim();
                let member = line[col + 1..].trim();
                if !cname.is_empty() && !member.is_empty() && !cname.contains(' ') {
                    let ci = ensure_class(cname, &mut classes, &mut idx_map);
                    if member.contains('(') {
                        classes[ci].methods.push(member.to_string());
                    } else {
                        classes[ci].attributes.push(member.to_string());
                    }
                }
            }
        }
    }

    ClassDiagram { classes, relations }
}

fn parse_er_as_class_diagram(lines: &[&str]) -> ClassDiagram {
    let mut classes: Vec<ClassBox> = Vec::new();
    let mut idx_map: HashMap<String, usize> = HashMap::new();
    let mut relations: Vec<ClassRelation> = Vec::new();
    let mut open_ent: Option<usize> = None;

    let ensure = |name: &str, classes: &mut Vec<ClassBox>, idx_map: &mut HashMap<String, usize>| -> usize {
        let clean = name.trim().to_string();
        if let Some(&i) = idx_map.get(&clean) {
            return i;
        }
        let i = classes.len();
        classes.push(ClassBox {
            name: clean.clone(),
            attributes: Vec::new(),
            methods: Vec::new(),
        });
        idx_map.insert(clean, i);
        i
    };

    for &line in lines {
        if let Some(ei) = open_ent {
            if line == "}" {
                open_ent = None;
            } else {
                classes[ei].attributes.push(line.to_string());
            }
            continue;
        }
        if line.ends_with('{') {
            let ename = line.trim_end_matches('{').trim();
            if !ename.is_empty() {
                let ei = ensure(ename, &mut classes, &mut idx_map);
                open_ent = Some(ei);
            }
            continue;
        }
        if let Some(pos) = line.find("--") {
            // Find left token before relationship symbols like `||--o{`
            let left_seg = line[..pos].trim();
            let left = left_seg.split_whitespace().next().unwrap_or("").trim();
            let right_part = line[pos + 2..].trim();
            let (right_and_sym, lbl) = if let Some(col) = right_part.find(':') {
                (right_part[..col].trim(), Some(right_part[col + 1..].trim().trim_matches('"').to_string()))
            } else {
                (right_part, None)
            };
            let right = right_and_sym
                .split_whitespace()
                .last()
                .unwrap_or("")
                .trim();
            if !left.is_empty() && !right.is_empty() {
                ensure(left, &mut classes, &mut idx_map);
                ensure(right, &mut classes, &mut idx_map);
                relations.push(ClassRelation {
                    from: left.to_string(),
                    to: right.to_string(),
                    kind: "ER".to_string(),
                    label: lbl,
                });
            }
        }
    }
    ClassDiagram { classes, relations }
}

// ---- Pie Chart Parser ----

fn parse_pie(lines: &[&str]) -> PieDiagram {
    let mut title = String::new();
    let mut slices = Vec::new();
    let header = lines[0];
    if let Some(idx) = header.to_ascii_lowercase().find("title ") {
        title = header[idx + 6..].trim().to_string();
    }
    for &line in &lines[1..] {
        if line.to_ascii_lowercase().starts_with("title ") {
            title = line[6..].trim().to_string();
            continue;
        }
        if let Some(col) = line.rfind(':') {
            let lbl = line[..col].trim().trim_matches('"').to_string();
            if let Ok(val) = line[col + 1..].trim().parse::<f64>() {
                if val > 0.0 {
                    slices.push(PieSlice { label: lbl, value: val });
                }
            }
        }
    }
    PieDiagram { title, slices }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_flowchart_sequence_pie_class_parsing() {
        let fc = parse_mermaid(
            "flowchart TD\n  A[Start] --> B{Valid?}\n  B -->|Yes| C([Save])\n  B -->|No| D[(DB)]\n",
        );
        match fc {
            MermaidDiagram::Flowchart(d) => {
                assert_eq!(d.dir, FlowDir::TD);
                assert_eq!(d.nodes.len(), 4);
                assert_eq!(d.edges.len(), 3);
                assert_eq!(d.edges[1].label.as_deref(), Some("Yes"));
            }
            _ => panic!("Expected Flowchart"),
        }

        let seq = parse_mermaid(
            "sequenceDiagram\n  participant U as User\n  participant S as Server\n  U->>S: Login\n  S-->>U: Token\n",
        );
        match seq {
            MermaidDiagram::Sequence(s) => {
                assert_eq!(s.participants.len(), 2);
                assert_eq!(s.messages.len(), 2);
                assert!(s.messages[1].dashed);
            }
            _ => panic!("Expected Sequence"),
        }

        let pie = parse_mermaid("pie title Languages\n  \"Rust\" : 60\n  \"Python\" : 40\n");
        match pie {
            MermaidDiagram::Pie(p) => {
                assert_eq!(p.title, "Languages");
                assert_eq!(p.slices.len(), 2);
            }
            _ => panic!("Expected Pie"),
        }
    }
}
