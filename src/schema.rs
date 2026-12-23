use crate::java::{Class, Member, parse};
use openidea_plugin::{Project, Task};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::rc::Rc;

type Result<T> = std::result::Result<T, String>;
type Vars = BTreeMap<String, String>;
const MAX_TYPES: usize = 128;
const CACHE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Default)]
pub struct Cache {
    files: BTreeMap<String, (String, Rc<Class>)>,
    bytes: usize,
}

impl Cache {
    pub fn read(&mut self, path: &str, src: String) -> Result<Rc<Class>> {
        if let Some((old, class)) = self.files.get(path) {
            if old == &src { return Ok(class.clone()); }
        }
        let class = Rc::new(parse(&src)?);
        if self.bytes + src.len() > CACHE_BYTES || self.files.len() >= MAX_TYPES {
            self.files.clear();
            self.bytes = 0;
        }
        self.bytes += src.len();
        self.files.insert(path.into(), (src, class.clone()));
        Ok(class)
    }
}

pub trait Sources {
    fn locate(&self, name: &str, paths: &[String]) -> Result<(String, String)>;
}

pub struct Workspace<'a> {
    pub project: Project,
    pub task: &'a Task,
    pub root: String,
}

impl Sources for Workspace<'_> {
    fn locate(&self, name: &str, paths: &[String]) -> Result<(String, String)> {
        if self.task.is_cancelled() { return Err("已取消解析".into()); }
        self.task.report(0, None, Some(&format!("解析 {name}")));
        for path in paths {
            let local = format!("{root}/{path}", root=self.root);
            if let Ok(src) = self.project.read_file(&local) { return Ok((local, src)); }
        }
        let mut found: Vec<_> = self.project.symbols(name, 80)?.into_iter()
            .filter(|s| s.name == name).map(|s| s.location.path.replace('\\', "/"))
            .filter(|p| paths.iter().any(|suffix| p.ends_with(&format!("/{suffix}"))))
            .collect();
        if found.is_empty() {
            found = self.project.find_files(&format!("**/src/main/java/**/{name}.java"), 64)?
                .into_iter().map(|p| p.replace('\\', "/"))
                .filter(|p| paths.iter().any(|suffix| p.ends_with(&format!("/{suffix}")))).collect();
        }
        found.sort();
        found.dedup();
        if found.len() != 1 { return Err(format!("无法唯一定位 {name}，请检查源码、import 和项目索引")); }
        let path = found.remove(0);
        let src = self.project.read_file(&path)?;
        Ok((path, src))
    }
}

pub struct Models<'a> {
    pub schemas: Value,
    cache: &'a mut Cache,
    source: &'a dyn Sources,
    loaded: BTreeMap<String, Rc<Class>>,
    keys: Vars,
}

pub fn page_type(c: &Class, base: &str) -> Option<&'static str> {
    let name = base.rsplit('.').next()?;
    let full = match name {
        "Page" => "com.baomidou.mybatisplus.extension.plugins.pagination.Page",
        "IPage" => "com.baomidou.mybatisplus.core.metadata.IPage",
        "PageDTO" => "com.baomidou.mybatisplus.extension.plugins.pagination.dto.PageDTO",
        _ => return None,
    };
    if base.contains('.') { return (base == full).then_some(full); }
    let suffix = format!(".{name}");
    if let Some(import) = c.imports.iter().find(|s| s.ends_with(&suffix)) {
        return (import == full).then_some(full);
    }
    let package = full.rsplit_once('.')?.0;
    c.imports.contains(&format!("{package}.*")).then_some(full)
}

pub fn page_parameters() -> Value {
    json!({"type":"object","properties":{
        "current":{"type":"integer","format":"int64","description":"当前页码"},
        "size":{"type":"integer","format":"int64","description":"每页条数"}
    }})
}

fn resolve(c: &Class, name: &str, vars: &Vars) -> String {
    if let Some(v) = vars.get(name) { return v.clone(); }
    if let Some(inner) = c.nested.get(name) {
        return format!("{}.{}",c.package,inner.name);
    }
    if c.name.rsplit_once('.').is_some_and(|(_,leaf)| leaf == name) {
        return format!("{}.{}",c.package,c.name);
    }
    if name.contains('.') { return name.into(); }
    if let Some(page) = page_type(c,name) { return page.into(); }
    let suffix = format!(".{name}");
    c.imports.iter().find(|s| s.ends_with(&suffix)).cloned()
        .unwrap_or_else(|| format!("{}.{name}", c.package))
}

fn type_args(s: &str) -> Vec<&str> {
    let mut level = 0i32;
    s.split(|ch| {
        if ch == '<' { level += 1; }
        if ch == '>' { level -= 1; }
        ch == ',' && level == 0
    }).collect()
}

fn qualify(c: &Class, ty: &str, vars: &Vars) -> String {
    let mut out = String::new();
    for token in ty.split_inclusive(['<','>',',','[',']']) {
        let name = token.trim_end_matches(['<','>',',','[',']']);
        if !name.is_empty() { out.push_str(&resolve(c, name, vars)); }
        out.push_str(&token[name.len()..]);
    }
    out
}

pub fn required(m: &Member) -> bool {
    ["NotNull","NotEmpty","NotBlank"].iter().any(|k| m.attrs.contains_key(*k))
}

pub fn description(m: &Member) -> String {
    let mut notes = Vec::new();
    if !m.doc.is_empty() { notes.push(m.doc.clone()); }
    for (key, attrs) in &m.attrs {
        let rule = match key.as_str() {
            "NotBlank" => "不能为纯空白",
            "NotEmpty" => "不能为空",
            "NotNull" => "不能为 null",
            "Size" | "Length" | "Min" | "Max" | "DecimalMin" | "DecimalMax" |
            "Pattern" | "Email" | "Positive" | "PositiveOrZero" | "Negative" |
            "NegativeOrZero" | "Past" | "PastOrPresent" | "Future" | "FutureOrPresent" => "",
            _ => continue,
        };
        let args = attrs.iter()
            .filter(|(k,_)| matches!(k.as_str(),"min"|"max"|"value"|"regexp"|"inclusive"|"groups"|"flags"))
            .map(|(k,v)| format!("{k}={v}")).collect::<Vec<_>>();
        let mut note = format!("@{key}");
        if !args.is_empty() { note.push_str(&format!("({})",args.join(", "))); }
        let message = attrs.get("message").and_then(|v| serde_json::from_str::<String>(v).ok());
        let text = message.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or(rule);
        if !text.is_empty() { note.push_str(&format!(" {text}")); }
        notes.push(note);
    }
    let literal = |key: &str, attr: &str| m.attrs.get(key)?.get(attr)
        .and_then(|s| serde_json::from_str::<String>(s).ok()).filter(|s| !s.trim().is_empty());
    let json = literal("JsonFormat","pattern");
    let spring = literal("DateTimeFormat","pattern");
    // 同一 DTO 可同时用于 JSON 请求体和 Spring 参数绑定
    match (json, spring) {
        (Some(j), Some(s)) if j != s => {
            notes.push(format!("JSON 格式 {j}"));
            notes.push(format!("Spring 参数格式 {s}"));
        }
        (Some(j), Some(_)) => notes.push(format!("时间格式 {j}")),
        (Some(j), None) => notes.push(format!("JSON 格式 {j}")),
        (None, Some(s)) => notes.push(format!("Spring 参数格式 {s}")),
        _ => {}
    }
    if let Some(zone) = literal("JsonFormat","timezone") {
        notes.push(format!("JSON 时区 {zone}"));
    }
    notes.join("；")
}

impl<'a> Models<'a> {
    pub fn new(cache: &'a mut Cache, source: &'a dyn Sources) -> Self {
        Self { schemas: json!({}), cache, source, loaded: BTreeMap::new(), keys: Vars::new() }
    }

    fn load(&mut self, c: &Class, full: &str) -> Result<Rc<Class>> {
        if let Some(class) = self.loaded.get(full) { return Ok(class.clone()); }
        if let Some(inner) = c.nested.values().find(|inner| full == format!("{}.{}",c.package,inner.name)) {
            self.loaded.insert(full.into(),inner.clone());
            return Ok(inner.clone());
        }
        let name = full.rsplit('.').next().unwrap_or_default();
        if name.is_empty() || !full.chars().all(|x| x.is_alphanumeric() || "_$.".contains(x)) {
            return Err(format!("不支持的类型 {full}"));
        }
        let mut paths = vec![format!("{}.java", full.replace('.', "/"))];
        if full == format!("{}.{name}", c.package) {
            for package in c.imports.iter().filter_map(|s| s.strip_suffix(".*")) {
                paths.push(format!("{}/{name}.java", package.replace('.', "/")));
            }
        }
        let (path, src) = self.source.locate(name, &paths)?;
        let class = self.cache.read(&path, src)?;
        if class.name != name || !paths.contains(&format!("{}/{name}.java", class.package.replace('.', "/"))) {
            return Err(format!("源码声明与 {name} 不符"));
        }
        self.loaded.insert(full.into(), class.clone());
        Ok(class)
    }

    pub fn schema(&mut self, c: &Class, ty: &str, vars: &Vars, depth: usize) -> Result<Value> {
        if depth > 32 || ty.len() > 2048 { return Err("泛型或模型嵌套过深".into()); }
        if let Some(v) = vars.get(ty) {
            return self.schema(c, v, &Vars::new(), depth+1);
        }
        let ty = ty.strip_prefix("?extends").unwrap_or(ty);
        if let Some(item) = ty.strip_suffix("[]") {
            return Ok(json!({"type":"array","items":self.schema(c,item,vars,depth+1)?}));
        }
        let (base, args) = match ty.split_once('<') {
            Some((base, rest)) => (base, type_args(rest.strip_suffix('>').ok_or("泛型未闭合")?)),
            None => (ty, Vec::new()),
        };
        let name = base.rsplit('.').next().unwrap_or(base);
        let inner = args.last().copied().unwrap_or("Object");
        if page_type(c,base).is_some() {
            let mut page = page_parameters();
            let fields = &mut page["properties"];
            fields["total"] = json!({"type":"integer","format":"int64","description":"总记录数"});
            fields["pages"] = json!({"type":"integer","format":"int64","description":"总页数"});
            fields["records"] = json!({"type":"array","description":"当前页数据",
                "items":self.schema(c,inner,vars,depth+1)?});
            return Ok(page);
        }
        Ok(match name {
            "String" | "char" | "Character" | "UUID" | "LocalTime" => json!({"type":"string"}),
            "LocalDate" => json!({"type":"string","format":"date"}),
            "Date" | "Instant" | "LocalDateTime" | "OffsetDateTime" | "Timestamp" => json!({"type":"string","format":"date-time"}),
            "Long" | "long" | "BigInteger" => json!({"type":"integer","format":"int64"}),
            "int" | "Integer" | "Short" | "short" | "byte" | "Byte" => json!({"type":"integer","format":"int32"}),
            "BigDecimal" | "Float" | "Double" | "float" | "double" => json!({"type":"number"}),
            "boolean" | "Boolean" => json!({"type":"boolean"}),
            "MultipartFile" => json!({"type":"string","format":"binary"}),
            "Object" | "?" | "void" | "Void" => json!({}),
            "ResponseEntity" | "Optional" | "HttpEntity" => self.schema(c,inner,vars,depth+1)?,
            "Collection" | "List" | "ArrayList" | "Set" | "Iterable" => json!({"type":"array","items":self.schema(c,inner,vars,depth+1)?}),
            "Map" | "HashMap" | "LinkedHashMap" => json!({"type":"object","additionalProperties":self.schema(c,inner,vars,depth+1)?}),
            _ => {
                let full = resolve(c,base,vars);
                let actual: Vec<_> = args.iter().map(|s| qualify(c,s,vars)).collect();
                let identity = format!("{full}<{:?}", actual);
                let class = self.load(c,&full)?;
                let mut key = class.name.replace('.', "_");
                for a in &actual {
                    key.push('_');
                    key.push_str(&a.chars().map(|x| if x.is_ascii_alphanumeric() { x } else { '_' }).collect::<String>());
                }
                if !key.is_ascii() { return Err(format!("模型名需使用 ASCII 字符 {name}")); }
                let reference = json!({"$ref":format!("#/components/schemas/{key}")});
                if let Some(prev) = self.keys.get(&key) {
                    if prev != &identity { return Err(format!("模型重名 {name}")); }
                    return Ok(reference);
                }
                if self.keys.len() >= MAX_TYPES { return Err("依赖超过 128 个模型，请分接口上传".into()); }
                self.keys.insert(key.clone(),identity);
                let bindings: Vars = class.params.iter().cloned().zip(actual).collect();
                let schema = self.object(&class,&bindings,depth+1)?;
                self.schemas[&key] = schema;
                reference
            }
        })
    }

    fn object(&mut self, c: &Class, vars: &Vars, depth: usize) -> Result<Value> {
        if !c.variants.is_empty() { return Ok(json!({"type":"string","enum":c.variants})); }
        let mut obj = json!({"type":"object","properties":{}});
        let mut mandatory = Vec::new();
        for field in &c.fields {
            let name = field.attrs.get("JsonProperty").and_then(|a| a.get("value"))
                .map(|s| s.trim_matches('"')).unwrap_or(&field.name);
            let mut prop = self.schema(c,&field.ty,vars,depth)?;
            let doc = description(field);
            if !doc.is_empty() {
                if prop.get("$ref").is_some() { prop = json!({"allOf":[prop]}); }
                prop["description"] = json!(doc);
            }
            if required(field) { mandatory.push(name); }
            obj["properties"][name] = prop;
        }
        if !mandatory.is_empty() { obj["required"] = json!(mandatory); }
        if !c.parent.is_empty() && c.parent != "Object" {
            return Ok(json!({"allOf":[self.schema(c,&c.parent,vars,depth)?,obj]}));
        }
        Ok(obj)
    }
}
