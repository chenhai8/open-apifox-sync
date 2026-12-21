use crate::java::{Annotations, Class, Member};
use crate::schema::{Models, description, page_parameters, page_type, required};
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, String>;

fn route(attrs: &Annotations) -> Result<(String,String)> {
    let mut mappings = attrs.iter().filter(|(k,_)| k.ends_with("Mapping"));
    let Some((annotation, values)) = mappings.next() else { return Ok(Default::default()); };
    if mappings.next().is_some() { return Err("存在多个映射注解".into()); }
    let raw = values.get("path").or_else(|| values.get("value"));
    let path: String = match raw {
        Some(value) => serde_json::from_str(value).map_err(|_| format!("路径必须为单个字符串常量 {value}"))?,
        None => String::new(),
    };
    if path.contains('$') || path.contains(':') || path.contains('*') { return Err(format!("路径需手动解析 {path}")); }
    let verb = if annotation == "RequestMapping" {
        values.get("method").map(|v| v.trim_start_matches("RequestMethod.").to_ascii_lowercase()).unwrap_or_default()
    } else { annotation.trim_end_matches("Mapping").to_ascii_lowercase() };
    Ok((verb,path))
}

fn operation(c: &Class, m: &Member, models: &mut Models<'_>, path: &str) -> Result<Value> {
    let vars = BTreeMap::new();
    let mut op = json!({"summary":if m.doc.is_empty() { &m.name } else { &m.doc },
        "responses":{"200":{"description":"成功"}}});
    if m.ty != "void" {
        op["responses"]["200"]["content"] = json!({"application/json":{"schema":models.schema(c,&m.ty,&vars,0)?}});
    }
    let mut params = Vec::new();
    for a in &m.args {
        if matches!(a.ty.as_str(),"HttpServletRequest"|"HttpServletResponse"|"BindingResult"|"Principal")
            || a.attrs.contains_key("AuthenticationPrincipal") { continue; }
        if a.ty.contains("MultipartFile") || a.attrs.contains_key("RequestPart") {
            return Err(format!("{} 暂不支持 multipart",m.name));
        }
        // 分页入参只描述翻页信息，不查找泛型 T 的源码
        let base = a.ty.split_once('<').map_or(a.ty.as_str(), |(base,_)| base);
        let paging = page_type(c,base).is_some();
        let schema = if paging { page_parameters() } else { models.schema(c,&a.ty,&vars,0)? };
        if let Some(body) = a.attrs.get("RequestBody") {
            if op.get("requestBody").is_some() { return Err("存在多个请求体".into()); }
            op["requestBody"] = json!({"required":body.get("required").map(String::as_str)!=Some("false"),
                "content":{"application/json":{"schema":schema}}});
            continue;
        }
        let binding = [("PathVariable","path"),("RequestParam","query"),("RequestHeader","header"),("CookieValue","cookie")]
            .into_iter().find_map(|(key,loc)| a.attrs.get(key).map(|attr|(attr,loc)));
        if binding.is_none() && (paging || schema.get("$ref").is_some()) {
            let obj = if paging {
                &schema
            } else {
                let model = schema["$ref"].as_str().and_then(|s| s.rsplit('/').next()).ok_or("无法解析查询对象")?;
                &models.schemas[model]
            };
            let fields = obj["properties"].as_object().ok_or("查询对象含继承或枚举，请明确参数绑定")?;
            for (name,prop) in fields {
                let mandatory = obj["required"].as_array().is_some_and(|r| r.iter().any(|v| v.as_str()==Some(name)));
                let mut param = json!({"name":name,"in":"query","schema":prop,"required":mandatory});
                if let Some(doc) = prop.get("description") { param["description"] = doc.clone(); }
                params.push(param);
            }
            continue;
        }
        let (mut name, mut loc, mut mandatory) = (a.name.clone(), "query", required(a));
        if let Some((attr,kind)) = binding {
            loc = kind;
            if let Some(raw) = attr.get("name").or_else(|| attr.get("value")) {
                name = serde_json::from_str(raw).map_err(|_| "参数名需为字符串字面量")?;
            }
            mandatory = loc == "path" || (!attr.contains_key("defaultValue")
                && attr.get("required").map(String::as_str) != Some("false") && !a.ty.starts_with("Optional<"));
        }
        if loc == "path" && !path.contains(&format!("{{{name}}}")) { return Err(format!("路径参数 {name} 未匹配")); }
        let mut param = json!({"name":name,"in":loc,"required":mandatory,"schema":schema});
        let doc = description(a);
        if !doc.is_empty() { param["description"] = json!(doc); }
        params.push(param);
    }
    for expr in path.split('{').skip(1) {
        let (key,_) = expr.split_once('}').ok_or("路径占位符未闭合")?;
        if !params.iter().any(|p| p["in"]=="path" && p["name"]==key) { return Err(format!("缺少路径参数 {key}")); }
    }
    if !params.is_empty() { op["parameters"] = json!(params); }
    Ok(op)
}

pub fn build(c: &Class, cursor: Option<usize>, models: &mut Models<'_>) -> Result<(Value,Vec<String>)> {
    if !c.attrs.contains_key("RestController") && !c.attrs.contains_key("Controller") {
        return Err("只支持 @RestController 或 @Controller 类".into());
    }
    let (default, base) = route(&c.attrs)?;
    let mut paths = json!({});
    let mut list = Vec::new();
    for m in &c.methods {
        if cursor.is_some_and(|pos| pos < m.range.0 || pos >= m.range.1) { continue; }
        let (verb, sub) = route(&m.attrs)?;
        let verb = if verb.is_empty() { default.as_str() } else { &verb };
        if !matches!(verb, "get"|"post"|"delete"|"put"|"patch"|"options"|"head"|"trace") {
            return Err(format!("{} 需要明确单个 HTTP 方法",m.name));
        }
        let path = format!("/{}", [base.trim_matches('/'),sub.trim_matches('/')]
            .into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("/"));
        if !paths[&path][verb].is_null() { return Err(format!("重复路由 {verb} {path}")); }
        paths[&path][verb] = operation(c,m,models,&path)?;
        list.push(format!("{} {path}",verb.to_ascii_uppercase()));
    }
    if list.is_empty() { return Err("未选中路由，请将光标置于接口方法或其注释内".into()); }
    Ok((json!({"openapi":"3.0.3","info":{"title":c.name,"version":"1.0.0"},
        "paths":paths,"components":{"schemas":models.schemas}}),list))
}
