use crate::{Mapping, SyncPlugin, destination, scope::Scope, ProjectSettings};
use openidea_plugin::{Error, HttpRequest, Invocation, Project, host};
use openidea_plugin::views::{View, ViewEvent, Viewport, Views};
use serde_json::{Value, json};

const DIALOG: &str = "mapping";

pub fn open(ctx: &Invocation) -> Result<(),Error> {
    ctx.project().ok_or("请打开项目后，从工具菜单选择「Apifox · 配置项目映射」")?;
    host::reveal_view(DIALOG)
}

pub fn key(root: &str) -> String {
    // Stable workspace key without exposing the workspace path in UI messages
    let hash = root.bytes().fold(14695981039346656037u64, |h,b| (h ^ u64::from(b)).wrapping_mul(1099511628211));
    format!("mapping-{hash:016x}")
}

fn number(value: &Value) -> Result<u64,Error> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
        .filter(|id| *id > 0).ok_or_else(|| Error::Invalid("缺少有效的 Apifox ID".into()))
}

fn query(resource: &str, data: &Value) -> Result<HttpRequest,Error> {
    let mut path = String::from("https://api.apifox.com/api/v1/");
    let mut headers = vec![
        ("Authorization".to_string(),"Bearer {{secret:token}}".to_string()),
        ("X-Apifox-Api-Version".into(),"2026-05-28".into()),
        ("Accept".into(),"application/json".into()),
    ];
    let mut params = Vec::new();
    match resource {
        "user-projects" => path.push_str(resource),
        "api-versions" | "sprint-branches" | "modules" | "api-folders" => {
            let project = number(&data["project"])?;
            headers.push(("X-Project-Id".into(),project.to_string()));
            path.push_str(&format!("projects/{project}/{resource}"));
            if matches!(resource,"modules"|"api-folders") && data["branch"] != "" && !data["branch"].is_null() {
                let branch = number(&data["branch"])?;
                headers.push(("X-Branch-Id".into(),branch.to_string()));
                params.push(format!("branchId={branch}"));
            }
            if resource == "api-folders" { params.push(format!("moduleId={}",number(&data["module"])?)); }
        }
        _ => return Err("未知列表".into()),
    }
    if !params.is_empty() { path.push('?'); path.push_str(&params.join("&")); }
    Ok(HttpRequest { method:"GET".into(), url:path, headers, body:None, timeout_ms:Some(15000) })
}

fn options(resource: &str, items: &[Value], output: &mut Vec<Value>, parent: &str, depth: usize) -> Result<(),Error> {
    if depth > 32 { return Err("目录层级超限".into()); }
    for item in items {
        // Virtual roots and group nodes are not selectable upload targets
        let Ok(id) = number(&item["id"]) else {
            if resource == "user-projects" {
                return Err("项目列表返回了无效的项目 ID".into());
            }
            if let Some(children) = item["children"].as_array() {
                options(resource,children,output,parent,depth+1)?;
            }
            continue;
        };
        let id = id.to_string();
        let title = item["name"].as_str().or_else(|| item["title"].as_str()).unwrap_or_default();
        let label = match item.pointer("/team/name").and_then(Value::as_str) {
            Some(team) => format!("{team} / {title}"),
            None => format!("{parent}{title}"),
        };
        let mut option = json!({"id":id,"name":label});
        if resource == "api-folders" { option["title"] = json!(title); }
        output.push(option);
        if let Some(children) = item["children"].as_array() {
            options(resource,children, output, &format!("{label} / "),depth+1)?;
        }
    }
    Ok(())
}

pub fn list(resource: &str, data: &Value) -> Result<Vec<Value>,Error> {
    if !host::secret_is_set("token") { return Err("请先保存 API 访问令牌".into()); }
    let request = query(resource,data).map_err(|_| format!("{resource} 请求参数无效，请重新选择项目、分支或模块"))?;
    let response = host::fetch(&request).map_err(|_| Error::Failed("连接失败，请检查网络及插件权限".into()))?;
    match response.status {
        401 => return Err("令牌无效或已过期".into()),
        403 => return Err("当前账号无权读取此列表".into()),
        429 => return Err("请求频率受限，请稍后再试".into()),
        200..=299 => {}
        code => return Err(format!("Apifox {resource} 请求失败，HTTP {code}").into()),
    }
    let body: Value = serde_json::from_slice(&response.body).map_err(|_| "Apifox 响应格式错误")?;
    if body["success"] == false { return Err(format!("Apifox 拒绝读取 {resource}，请检查账号权限").into()); }
    let rows = body["data"].as_array().ok_or_else(|| format!("{resource} 未返回列表"))?;
    let mut result = Vec::new();
    options(resource,rows,&mut result,"",0)?;
    Ok(result)
}

pub fn controller_folder(row: &Mapping, title: &str, opts: &mut Value, doc: &mut Value) -> Result<Option<String>,Error> {
    if !row.folder.trim().is_empty() || title.is_empty() { return Ok(None); }
    if title.chars().any(char::is_control) {
        return Err("Controller 目录名包含控制字符，请手动选择目录".into());
    }
    let data = json!({"project":row.project,"branch":row.branch,"module":row.module});
    let folders = list("api-folders",&data)?;
    let mut matches = folders.iter().filter(|f| f["title"].as_str().is_some_and(|s| s.trim()==title));
    if let Some(folder) = matches.next() {
        if matches.next().is_some() {
            return Err(format!("存在多个同名目录「{title}」，请在项目映射中手动选择目录").into());
        }
        opts["targetEndpointFolderId"] = json!(number(&folder["id"])?);
        return Ok(Some(format!("{}（自动匹配）",folder["name"].as_str().unwrap_or(title))));
    }
    // 新目录交给导入请求创建，确认前只读目录列表
    let escaped = title.replace('\\',r"\\").replace('/',r"\/");
    let paths = doc["paths"].as_object_mut().ok_or("缺少接口路径")?;
    for path in paths.values_mut() {
        for operation in path.as_object_mut().ok_or("接口路径格式错误")?.values_mut() {
            operation["x-apifox-folder"] = json!(escaped);
        }
    }
    Ok(Some(format!("{title}（将在根目录下新建）")))
}

// Old mappings and manually entered IDs may not yet have a display name
pub fn describe(row: &Mapping, auto_folder: Option<&str>) -> Result<String,Error> {
    let data = json!({"project":row.project,"branch":row.branch,"module":row.module});
    let mut lines = Vec::new();
    for (field,label,id,default,resources) in [
        ("project","项目",&row.project,"",&["user-projects"][..]),
        ("branch","分支",&row.branch,"主分支",&["api-versions","sprint-branches"][..]),
        ("module","模块",&row.module,"",&["modules"][..]),
        ("folder","目录",&row.folder,auto_folder.unwrap_or("根目录"),&["api-folders"][..]),
    ] {
        let mut name = row.names.get(field).cloned().unwrap_or_default();
        if id.trim().is_empty() {
            name = default.into();
        } else if name.trim().is_empty() || name.as_str()==id.as_str() {
            for resource in resources {
                let values = list(resource,&data)?;
                if let Some(value) = values.iter().find(|item| item["id"]==id.as_str()) {
                    name = value["name"].as_str().unwrap_or_default().to_string();
                    break;
                }
            }
        }
        if name.trim().is_empty() || name.as_str()==id.as_str() || name.chars().any(char::is_control) {
            return Err(format!("无法确认{label}名称，请刷新目标列表并保存映射").into());
        }
        lines.push(format!("{label}  {name}"));
    }
    Ok(lines.join("\n"))
}

fn local_modules(project: &Project, root: &str) -> Result<Vec<String>,Error> {
    // Inspect file paths only, never parse the entire workspace on dialog open
    let mut paths = Vec::new();
    for file in project.find_files("**/*Controller.java", 10000)? {
        let path = file.replace('\\',"/");
        let relative = path.strip_prefix(&format!("{root}/")).unwrap_or(&path);
        if relative.split('/').any(|s| s.eq_ignore_ascii_case("feign") || s == "target") { continue; }
        if relative.starts_with("src/main/java/") {
            paths.push(".".to_owned());
        } else if let Some((dir,_)) = relative.rsplit_once("/src/main/java/") {
            paths.push(dir.to_owned());
        }
    }
    paths.sort();
    paths.dedup();
    Ok(paths)
}

fn handle_message(ctx: &Invocation, msg: &Value) -> Result<Value,Error> {
    let project = ctx.project().ok_or("请在项目中打开配置页")?;
    let root = project.root()?.replace('\\',"/");
    let workspace = key(&root);
    if msg["op"] != "init" && msg["workspace"].as_str() != Some(workspace.as_str()) {
        return Err("当前项目已切换，请重新打开映射页".into());
    }
    match msg["op"].as_str().unwrap_or_default() {
        "init" => {
            let scope = Scope::read(&project,&root)?;
            Ok(json!({"workspace":workspace,"stored":host::secret_is_set("token"),
                "repository":key(&scope.repository),"global":scope.global,
                "shared":scope.repository.starts_with("git:") || scope.repository!=root,
                "projectSettings":scope.settings(&root,false)?,"globalSettings":scope.settings(&root,true)?}))
        }
        "local" => Ok(json!(local_modules(&project,&root)?)),
        "token" => {
            let token = msg["token"].as_str().unwrap_or_default().trim();
            if token.is_empty() || token.len()>4096 || token.chars().any(char::is_whitespace) {
                return Err("请只填写令牌本身".into());
            }
            host::secret_set("token",token).map_err(|_| "无法保存令牌，请检查 Secrets 权限")?;
            Ok(Value::Null)
        }
        "save" => {
            let rows: Vec<Mapping> = serde_json::from_value(msg["rows"].clone()).map_err(|_| "映射格式错误")?;
            if rows.len()>1000 { return Err("映射数量超过上限".into()); }
            for row in rows.iter().filter(|r| r.enabled) {
                if row.source.trim().is_empty() || row.source.len()>1024 { return Err("请填写代码模块".into()); }
                destination(&rows,Some(&row.source))?;
            }
            let strategy = msg["strategy"].as_str().unwrap_or_default();
            if !matches!(strategy,"KEEP_EXISTING"|"AUTO_MERGE"|"OVERWRITE_EXISTING") {
                return Err("未知覆盖策略".into());
            }
            let settings = ProjectSettings { rows, strategy:strategy.to_owned() };
            let scope = Scope::read(&project,&root)?;
            if msg["repository"] != key(&scope.repository).as_str() {
                return Err("仓库已切换，请重新打开映射页".into());
            }
            scope.save(msg["global"].as_bool().ok_or("请选择配置范围")?,&settings)?;
            Ok(Value::Null)
        }
        resource => {
            let _task = host::begin_task("读取 Apifox 列表",false);
            Ok(json!(list(resource,msg)?))
        }
    }
}

impl Views for SyncPlugin {
    fn render(&mut self, view: &str, _: Option<Viewport>, _: &Invocation) -> Result<View,Error> {
        Err(Error::NotFound(view.to_string()))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(),Error> {
        if view != DIALOG { return Ok(()); }
        let ViewEvent::Message(message) = event else { return Ok(()); };
        let msg: Value = serde_json::from_str(&message).map_err(|_| "无效请求")?;
        let id = msg["id"].as_u64().ok_or("缺少请求编号")?;
        let reply = match handle_message(ctx,&msg) {
            Ok(data) => json!({"id":id,"data":data}),
            Err(err) => json!({"id":id,"error":err.to_string()}),
        };
        host::post_view_message(DIALOG,&reply.to_string())
    }
}
