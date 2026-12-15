mod api;
mod java;
mod schema;
#[cfg(test)]
mod tests;

use openidea_plugin::{ContentTab, Error, HttpRequest, Invocation, NotificationLevel, Plugin, host, register_plugin, text};
use schema::{Cache, Models, Workspace};
use serde::Deserialize;
use serde_json::{Value,json};

#[derive(Default)]
struct SyncPlugin {
    cache: Cache,
}

#[derive(Deserialize,Debug)]
struct Mapping {
    enabled: bool,
    source: String,
    project: String,
    module: String,
    #[serde(default)]
    branch: String,
    #[serde(default)]
    folder: String,
}

fn destination(rows: &[Mapping], module: Option<&str>) -> Result<(u64,Value),Error> {
    let mut selected = rows.iter().filter(|m| m.enabled && module.is_none_or(|name|
        !m.source.trim().is_empty() && (name == m.source.trim() || name.rsplit('/').next()==Some(m.source.trim()))));
    let row = selected.next().ok_or("请在 open-apifox-sync 设置中启用并配置当前模块")?;
    if module.is_some() && selected.next().is_some() { return Err("当前模块匹配多条配置，请保留一条".into()); }
    let id = |s: &str| s.trim().parse::<u64>().ok().filter(|n| *n>0).ok_or("目标 ID 必须是正整数");
    let mut opts = json!({"moduleId":id(&row.module)?});
    if !row.branch.trim().is_empty() { opts["targetBranchId"] = json!(id(&row.branch)?); }
    if !row.folder.trim().is_empty() { opts["targetEndpointFolderId"] = json!(id(&row.folder)?); }
    Ok((id(&row.project)?,opts))
}

fn mappings() -> Result<Vec<Mapping>,Error> {
    serde_json::from_str(&host::setting("mappings").unwrap_or_else(|| "[]".into()))
        .map_err(|_| Error::Invalid("请检查代码模块映射表".into()))
}

fn request(project: u64, action: &str, body: Value) -> Result<Value, Error> {
    if !host::secret_is_set("token") { return Err("请在插件 Secrets 中填写 Apifox 访问令牌".into()); }
    let data = body.to_string();
    if data.contains("{{secret:") || data.len() > 8*1024*1024 {
        return Err("文档含保留的密钥占位符或超过 8 MiB，已停止发送".into());
    }
    let response = host::fetch(&HttpRequest {
        method: "POST".into(),
        url: format!("https://api.apifox.com/v1/projects/{project}/{action}-openapi?locale=zh-CN"),
        headers: vec![
            ("Authorization".into(),"Bearer {{secret:token}}".into()),
            ("X-Apifox-Api-Version".into(),"2024-03-28".into()),
            ("Content-Type".into(),"application/json".into()),
        ],
        body: Some(data.into_bytes()),
        timeout_ms: Some(20000),
    }).map_err(|_| Error::Failed("网络请求未完成，请检查权限或网络，上传时请先核对远端状态".into()))?;
    if !(200..300).contains(&response.status) {
        let hint = match response.status {
            401 | 403 => "检查令牌和项目权限",
            429 => "请求过于频繁",
            _ => "检查项目、分支、模块、目录 ID 和接口定义",
        };
        return Err(format!("Apifox HTTP {}，{hint}",response.status).into());
    }
    serde_json::from_slice(&response.body).map_err(|_| Error::Failed("响应不是有效 JSON，请核对远端结果".into()))
}

fn test_token() -> Result<(),Error> {
    let (project,opts) = destination(&mappings()?,None)?;
    let mut body = json!({"scope":{"type":"SELECTED_TAGS","selectedTags":["__open_apifox_sync_probe__"]},
        "oasVersion":"3.0","exportFormat":"JSON","moduleId":opts["moduleId"]});
    if let Some(id) = opts.get("targetBranchId") { body["branchId"] = id.clone(); }
    let result = request(project,"export",body)?;
    if !result["openapi"].is_string() { return Err("未收到 OpenAPI 文档，无法确认读取权限".into()); }
    host::notify(NotificationLevel::Info,"open-apifox-sync","令牌及目标模块读取测试成功，未验证写入权限");
    Ok(())
}

fn payload(doc: &Value, mut opts: Value, strategy: &str) -> Result<Value,Error> {
    if !matches!(strategy,"KEEP_EXISTING"|"AUTO_MERGE"|"OVERWRITE_EXISTING") {
        return Err("未知覆盖策略".into());
    }
    opts["endpointOverwriteBehavior"] = json!(strategy);
    opts["schemaOverwriteBehavior"] = json!(strategy);
    opts["deleteUnmatchedResources"] = json!(false);
    opts["updateFolderOfChangedEndpoint"] = json!(false);
    Ok(json!({"input":doc.to_string(),"options":opts}))
}

fn report(result: Value) -> Result<(), Error> {
    let counts = &result["data"]["counters"];
    let count = |key: &str| counts[key].as_u64().ok_or("缺少导入计数，请查看 Apifox 确认状态");
    let message = format!("新增 {}，更新 {}，忽略 {}，失败 {}",
        count("endpointCreated")?,count("endpointUpdated")?,count("endpointIgnored")?,count("endpointFailed")?);
    if counts.as_object().is_some_and(|obj| obj.iter().any(|(k,v)| k.ends_with("Failed") && v.as_u64().unwrap_or(1)>0)) {
        return Err(format!("存在接口、模型或目录失败，{message}，请核对远端").into());
    }
    host::notify(NotificationLevel::Info,"Apifox 导入结果",&message);
    Ok(())
}

fn preview(doc: &Value) -> Result<(), Error> {
    let content = serde_json::to_string_pretty(doc).map_err(|_| "无法生成预览")?;
    host::open_content_tab(&ContentTab {
        key:"openapi".into(), title:"Apifox · OpenAPI 预览".into(),
        file_name:String::from("openapi.json").into(), language:String::from("json").into(),
        content, read_only:true, actions:vec![],
    })
}

impl Plugin for SyncPlugin {
    fn run_command(&mut self, id: &str, ctx: &Invocation, _: Option<&str>) -> Result<Option<String>, Error> {
        if id == "test" {
            let _task = host::begin_task("验证 Apifox 读取权限",false);
            test_token()?;
            return Ok(None);
        }
        if !matches!(id,"preview"|"preview-class"|"upload"|"upload-class") {
            return Err(Error::NotFound(id.into()));
        }
        let editor = ctx.editor().ok_or("请打开 Java Controller")?;
        let project = ctx.project().ok_or("请打开项目")?;
        let path = editor.path().replace('\\',"/");
        if !path.ends_with(".java") || path.split('/').any(|part| part.eq_ignore_ascii_case("feign")) {
            return Err("请选择非 Feign 的 Java Controller".into());
        }
        let (dir,_) = path.rsplit_once("/src/main/java/").ok_or("请打开 src/main/java 下的源码")?;
        let base = project.root()?.replace('\\',"/");
        let relative = dir.strip_prefix(&format!("{base}/")).unwrap_or(dir);
        let src = editor.document()?.text;
        let cursor = if id.ends_with("-class") { None } else {
            let range = editor.selections()?.first().copied().ok_or("未获取到光标")?;
            Some(text::offset(&src,range.start).ok_or("光标已失效")?)
        };
        let task = host::begin_task("生成 Apifox 文档",true);
        let workspace = Workspace { project, task:&task, root:format!("{dir}/src/main/java") };
        let c = self.cache.read(&path,src)?;
        let mut models = Models::new(&mut self.cache,&workspace);
        let (doc,routes) = api::build(&c,cursor,&mut models)?;
        if task.is_cancelled() { return Err(Error::Cancelled); }
        if id.starts_with("preview") {
            preview(&doc)?;
            return Ok(None);
        }
        let (project,opts) = destination(&mappings()?,Some(relative))?;
        let strategy = host::setting_string("strategy").unwrap_or_else(|| "KEEP_EXISTING".into());
        let summary = format!("来源 {relative}\n项目 {project}\n目标 {opts}\n未填分支为主分支，未填目录为根目录\n接口及模型策略 {strategy}\n将发送 OpenAPI 文档和注释，共 {} 个接口\n{}",
            routes.len(),routes.join("\n"));
        if host::confirm("确认上传到 Apifox？",&summary)? && !task.is_cancelled() {
            task.report(0,None,Some("上传到 Apifox"));
            report(request(project,"import",payload(&doc,opts,&strategy)?)?)?;
        }
        Ok(None)
    }
}

register_plugin!(SyncPlugin);
