use regex::Regex;
use std::collections::BTreeMap;
use std::sync::LazyLock;
use std::rc::Rc;

type Result<T> = std::result::Result<T, String>;
pub type Annotations = BTreeMap<String, BTreeMap<String, String>>;

#[derive(Clone, Debug, Default)]
pub struct Member {
    pub name: String,
    pub ty: String,
    pub doc: String,
    pub attrs: Annotations,
    pub args: Vec<Member>,
    pub range: (usize, usize),
}

#[derive(Default, Debug)]
pub struct Class {
    pub package: String,
    pub folder: String,
    pub imports: Vec<String>,
    pub name: String,
    pub attrs: Annotations,
    pub params: Vec<String>,
    pub parent: String,
    pub fields: Vec<Member>,
    pub nested: BTreeMap<String, Rc<Class>>,
    pub methods: Vec<Member>,
    pub variants: Vec<String>,
}

// Keep comments and literals atomic so braces in examples cannot change method boundaries
static TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(
    r#"(?s)//[^\n]*|/\*.*?\*/|""".*?"""|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|[a-zA-Z0-9_$\x{80}-\x{10ffff}]+|[^ \r\n\t]"#
).unwrap());

pub fn parts<'a>(tokens: &'a [&'a str]) -> Vec<&'a [&'a str]> {
    let mut depth = 0i32;
    tokens.split(|s| {
        match *s {
            "(" | "{" | "<" | "[" => depth += 1,
            ")" | "}" | ">" | "]" => depth -= 1,
            _ => {}
        }
        *s == "," && depth == 0
    }).filter(|p| !p.is_empty()).collect()
}

fn close(t: &[&str], start: usize, right: &str) -> Result<usize> {
    let mut depth = 0;
    for i in start..t.len() {
        if t[i] == t[start] { depth += 1; }
        if t[i] == right {
            depth -= 1;
            if depth == 0 { return Ok(i); }
        }
    }
    Err(format!("缺少匹配的 {right}，请检查 Java 语法"))
}

fn prefix(t: &[&str]) -> Result<(Member, usize)> {
    let mut m = Member::default();
    let mut i = 0;
    while i < t.len() {
        match t[i] {
            s if s.starts_with("/**") => {
                m.doc = s.trim_start_matches("/**").trim_end_matches("*/").lines()
                    .map(|s| s.trim().trim_start_matches('*').trim())
                    .take_while(|s| !s.starts_with('@')).filter(|s| !s.is_empty())
                    .collect::<Vec<_>>().join(" ");
            }
            "@" => {
                i += 1;
                while t.get(i + 1) == Some(&".") { i += 2; }
                let name = *t.get(i).ok_or("缺少注解名")?;
                let attrs = m.attrs.entry(name.into()).or_default();
                if t.get(i + 1) == Some(&"(") {
                    let end = close(t, i + 1, ")")?;
                    for p in parts(&t[i + 2..end]) {
                        let (key, val) = if p.get(1) == Some(&"=") { (p[0], &p[2..]) } else { ("value", p) };
                        attrs.insert(key.into(), val.concat());
                    }
                    i = end;
                }
            }
            "public" | "protected" | "private" | "final" | "static" | "abstract" |
            "synchronized" | "transient" | "volatile" | "default" => {}
            _ => break,
        }
        i += 1;
    }
    Ok((m, i))
}

fn arg(t: &[&str]) -> Result<Member> {
    let (mut m, start) = prefix(t)?;
    if start + 2 > t.len() { return Err("无法识别方法参数".into()); }
    m.name = t[t.len()-1].into();
    m.ty = t[start..t.len()-1].concat();
    Ok(m)
}

pub fn parse(src: &str) -> Result<Class> {
    if src.len() > 1024 * 1024 { return Err("单个 Java 文件超过 1 MiB".into()); }
    let mut t: Vec<_> = TOKEN.find_iter(src).map(|x| x.as_str())
        .filter(|s| !s.starts_with("//") && (!s.starts_with("/*") || s.starts_with("/**"))).collect();
    // 跳过泛型元素注解，避免把注解括号当作方法或把元素约束算到字段上
    let mut kept = 0;
    let mut pos = 0;
    while pos < t.len() {
        if t[pos] == "@" && kept > 0 && t[kept-1] == "<" {
            let (_,skip) = prefix(&t[pos..])?;
            pos += skip;
        } else {
            t[kept] = t[pos];
            kept += 1;
            pos += 1;
        }
    }
    t.truncate(kept);
    let mut c = Class::default();
    let mut i = 0;
    while i < t.len() {
        if t[i] == "\u{feff}" { i += 1; continue; }
        if t[i].starts_with("/**") && matches!(t.get(i+1).copied(), Some("package" | "import")) {
            i += 1;
            continue;
        }
        if !matches!(t[i], "package" | "import") { break; }
        let n = t[i..].iter().position(|s| *s == ";").ok_or("不完整的包声明")? + i;
        let name = t[i+1..n].concat();
        if t[i] == "package" { c.package = name; } else { c.imports.push(name); }
        i = n + 1;
    }
    parse_class(src,&t[i..],c,0)
}

fn parse_class(src: &str, t: &[&str], mut c: Class, depth: usize) -> Result<Class> {
    if depth > 32 { return Err("内部类嵌套过深".into()); }
    let mut i = 0;
    let (head, skip) = prefix(t)?;
    // 只取类注释标题，避免把作者、日期和详细说明作为目录名
    c.folder = t[i..i+skip].iter().rev().find(|s| s.starts_with("/**"))
        .and_then(|s| s.trim_start_matches("/**").trim_end_matches("*/").lines()
            .map(|line| line.trim().trim_start_matches('*').trim())
            .find(|line| !line.is_empty() && !line.starts_with('@')))
        .unwrap_or_default().to_string();
    if c.folder.is_empty() {
        for (annotation,key) in [("Tag","name"),("Api","tags")] {
            if let Some(value) = head.attrs.get(annotation).and_then(|a| a.get(key)) {
                if let Ok(label) = serde_json::from_str::<String>(value) {
                    c.folder = label.trim().to_string();
                    if !c.folder.is_empty() { break; }
                }
            }
        }
    }
    c.attrs = head.attrs;
    i += skip;
    let kind = *t.get(i).ok_or("未找到 Java 类")?;
    if !matches!(kind, "class" | "enum" | "record") || c.attrs.contains_key("FeignClient") {
        return Err("跳过 Feign、接口或非实体声明".into());
    }
    let name = *t.get(i+1).ok_or("缺少类型名")?;
    if !c.name.is_empty() { c.name.push('.'); }
    c.name.push_str(name);
    i += 2;
    if t.get(i) == Some(&"<") {
        let end = close(&t, i, ">")?;
        c.params = parts(&t[i+1..end]).iter().map(|p| p[0].to_owned()).collect();
        i = end + 1;
    }
    if kind == "record" && t.get(i) == Some(&"(") {
        let end = close(&t, i, ")")?;
        c.fields = parts(&t[i+1..end]).into_iter().map(arg).collect::<Result<_>>()?;
        i = end + 1;
    }
    let open = t[i..].iter().position(|x| *x == "{").ok_or("缺少类体")? + i;
    if t.get(i) == Some(&"extends") {
        let end = t[i..open].iter().position(|x| *x == "implements").map_or(open, |n| i+n);
        c.parent = t[i+1..end].concat();
    }
    let end = close(&t, open, "}")?;
    i = open + 1;
    if kind == "enum" {
        let n = t[i..end].iter().position(|s| *s == ";").map_or(end, |n| i+n);
        for p in parts(&t[i..n]) {
            let (_, skip) = prefix(p)?;
            if let Some(name) = p.get(skip) { c.variants.push((*name).into()); }
        }
        return Ok(c);
    }
    let offset = |s: &str| s.as_ptr() as usize - src.as_ptr() as usize;
    while i < end {
        let first = i;
        let (mut m, skip) = prefix(&t[i..end])?;
        i += skip;
        if matches!(t.get(i).copied(), Some("class" | "record" | "enum")) {
            let name = *t.get(i+1).ok_or("缺少内部类名")?;
            let open = t[i..end].iter().position(|s| *s == "{").ok_or("缺少内部类体")? + i;
            let last = close(t,open,"}")?;
            let child = Class { package:c.package.clone(), imports:c.imports.clone(),
                name:c.name.clone(), ..Class::default() };
            let inner = parse_class(src,&t[first..=last],child,depth+1)?;
            c.nested.insert(name.to_owned(),Rc::new(inner));
            i = last+1;
            continue;
        }
        let start = i;
        while i < end && !matches!(t[i], "(" | "=" | ";" | "{") { i += 1; }
        if i == end { break; }
        let method = t[i] == "(";
        if i >= start + 2 {
            m.name = t[i-1].into();
            m.ty = t[start..i-1].concat();
        }
        if method {
            let last = close(&t, i, ")")?;
            if m.attrs.keys().any(|k| k.ends_with("Mapping")) {
                m.args = parts(&t[i+1..last]).into_iter().map(arg).collect::<Result<_>>()?;
            }
            i = last + 1;
        }
        while i < end && !matches!(t[i], "{" | ";") { i += 1; }
        if i == end { break; }
        let block = t[i] == "{";
        if block { i = close(&t, i, "}")?; }
        m.range = (offset(t[first]), offset(t[i]) + 1);
        if method && m.attrs.keys().any(|k| k.ends_with("Mapping")) {
            c.methods.push(m);
        } else if !method && !block && !m.name.is_empty() && !m.attrs.contains_key("JsonIgnore")
            && !t[first..start].iter().any(|s| matches!(*s, "static" | "transient")) {
            c.fields.push(m);
        }
        i += 1;
    }
    Ok(c)
}
