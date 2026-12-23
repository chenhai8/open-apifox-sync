use super::*;
use openidea_plugin::{HttpResponse, mock::MockHost};
use std::cell::Cell;

struct Fixture(Cell<usize>);

impl schema::Sources for Fixture {
    fn locate(&self, name: &str, paths: &[String]) -> Result<(String,String),String> {
        self.0.set(self.0.get()+1);
        let src = match name {
            "R" => "package shared; public class R<T> { private T data; private int code; }",
            "DailyReportPushDto" => r#"package demo;
                import java.util.List;
                @Data public class DailyReportPushDto {
                    /** 推送规则 */
                    @NotNull(message = PushConfigConstant.LIST) @Valid
                    private List<@NotNull(message = PushConfigConstant.LIST) Rule> processList;
                    private List<@jakarta.validation.constraints.NotNull Rule> optionalList;
                    @Data public static class Rule {
                        /** 项目编号 */
                        @NotBlank(message = PushConfigConstant.PROJECT)
                        @Size(max = 50, message = PushConfigConstant.PROJECT)
                        private String projectCode;
                        private String projectAlias = "";
                        private Rule next;
                        private Detail detail;
                        static class Detail { private Long id; }
                    }
                }"#,
            "Item" => r#"package demo; public class Item {
                /** 产品码 */ @NotBlank @JsonProperty("product") private String code;
                private Status state;
                private Item parent;
                @JsonIgnore private String secret;
                private static final long serialVersionUID = 1L;
            }"#,
            "Filter" => r#"package demo; class Filter {
                /** 产品编号 */ @NotBlank(message="编号不能为空") @Size(max=20) private String code;
                /** 开始时间 */ @NotNull
                @JsonFormat(pattern="yyyy-MM-dd HH:mm:ss", timezone="GMT+8")
                @DateTimeFormat(pattern="yyyy-MM-dd HH:mm:ss") private LocalDateTime start;
                @JsonFormat(pattern="yyyy/MM/dd") @DateTimeFormat(pattern="yyyy-MM-dd") private LocalDate end;
                @NotEmpty private List<String> names;
            }"#,
            "Status" => "package demo; public enum Status { ON(1), OFF(0); }",
            _ => return Err(format!("unexpected read {name}")),
        };
        Ok((paths[0].clone(),src.into()))
    }
}

const EXAMPLE: &str = r#"
package demo;
import shared.R;
import java.util.List;
@RestController
@RequestMapping(value="/factory")
public class Orders {
    /** 根据产品码查询
     * @return 查询结果
     */
    @PostMapping(path="/item/{id}")
    public R<List<Item>> get(@PathVariable("id") Long key, @RequestBody @Valid Item input) {
        String ignore = "}"; // @GetMapping("/wrong")
        return null;
    }
    @GetMapping("/other")
    public Unrelated other() { return null; }
}"#;

#[test]
fn reads_only_selected_dependencies_and_resolves_recursive_models() {
    let source = Fixture(Cell::new(0));
    let mut cache = Cache::default();
    let mut models = Models::new(&mut cache,&source);
    let c = java::parse(EXAMPLE).unwrap();
    let (doc,list) = api::build(&c,EXAMPLE.find("return null"),&mut models).unwrap();
    assert_eq!(list,vec!["POST /factory/item/{id}"]);
    assert_eq!(source.0.get(),3);
    let op = &doc["paths"]["/factory/item/{id}"]["post"];
    assert_eq!(op["summary"],"根据产品码查询");
    assert_eq!(op["parameters"][0]["name"],"id");
    assert_eq!(op["parameters"][0]["schema"]["format"],"int64");
    assert_eq!(op["requestBody"]["required"],true);
    let schemas = &doc["components"]["schemas"];
    let item = &schemas["Item"];
    assert_eq!(item["required"],json!(["product"]));
    assert_eq!(item["properties"]["product"]["description"],"产品码；@NotBlank 不能为纯空白");
    assert_eq!(item["properties"]["parent"]["$ref"],"#/components/schemas/Item");
    assert_eq!(item["properties"].as_object().unwrap().len(),3);
    assert_eq!(schemas["Status"]["enum"],json!(["ON","OFF"]));
    let response = op["responses"]["200"]["content"]["application/json"]["schema"]["$ref"].as_str().unwrap();
    assert_eq!(doc.pointer(&response[1..]).unwrap()["properties"]["data"]["items"]["$ref"],"#/components/schemas/Item");
}

#[test]
fn carries_validation_and_time_notes_to_body_and_query() {
    let source = Fixture(Cell::new(0));
    let mut cache = Cache::default();
    let mut models = Models::new(&mut cache,&source);
    let c = java::parse(r#"package demo; @RestController class Orders {
        @PostMapping("/save") public void save(@Valid @RequestBody Filter input) {}
        @GetMapping("/search") public void search(Filter filter,
            @RequestParam(required=false) @DateTimeFormat(pattern="HH:mm") LocalTime at) {}
    }"#).unwrap();
    let (doc,_) = api::build(&c,None,&mut models).unwrap();
    let filter = &doc["components"]["schemas"]["Filter"];
    assert_eq!(filter["required"],json!(["code","start","names"]));
    let fields = &filter["properties"];
    assert_eq!(fields["code"]["description"],"产品编号；@NotBlank 编号不能为空；@Size(max=20)");
    assert_eq!(fields["start"]["description"],"开始时间；@NotNull 不能为 null；时间格式 yyyy-MM-dd HH:mm:ss；JSON 时区 GMT+8");
    assert_eq!(fields["end"]["description"],"JSON 格式 yyyy/MM/dd；Spring 参数格式 yyyy-MM-dd");
    let params = doc["paths"]["/search"]["get"]["parameters"].as_array().unwrap();
    let start = params.iter().find(|p| p["name"]=="start").unwrap();
    assert_eq!(start["required"],true);
    assert_eq!(start["description"],fields["start"]["description"]);
    let at = params.iter().find(|p| p["name"]=="at").unwrap();
    assert_eq!(at["required"],false);
    assert_eq!(at["description"],"Spring 参数格式 HH:mm");
}

#[test]
fn pagination_skips_input_generic_and_preserves_response_records() {
    let source = Fixture(Cell::new(0));
    let mut cache = Cache::default();
    let mut models = Models::new(&mut cache,&source);
    let c = java::parse(r#"package demo;
        import shared.R;
        import com.baomidou.mybatisplus.core.metadata.IPage;
        import com.baomidou.mybatisplus.extension.plugins.pagination.Page;
        @RestController class Reports {
            @GetMapping("/list") public R<IPage<Item>> list(Page<MissingDto> page, Filter filter) {}
        }"#).unwrap();
    let (doc,_) = api::build(&c,None,&mut models).unwrap();
    let op = &doc["paths"]["/list"]["get"];
    let params = op["parameters"].as_array().unwrap();
    assert_eq!(params.len(),6);
    for name in ["current","size"] {
        let param = params.iter().find(|p| p["name"]==name).unwrap();
        assert_eq!(param["in"],"query");
        assert_eq!(param["required"],false);
        assert_eq!(param["schema"]["format"],"int64");
    }
    assert!(params.iter().any(|p| p["name"]=="code" && p["required"]==true));
    let wrapper = op["responses"]["200"]["content"]["application/json"]["schema"]["$ref"].as_str().unwrap();
    let fields = &doc.pointer(&wrapper[1..]).unwrap()["properties"]["data"]["properties"];
    assert_eq!(fields["records"]["items"]["$ref"],"#/components/schemas/Item");
    assert_eq!(fields["total"]["type"],"integer");
    assert_eq!(fields["pages"]["type"],"integer");
    assert_eq!(source.0.get(),4);
}

#[test]
fn pagination_body_ignores_missing_type_and_respects_other_imports() {
    let source = Fixture(Cell::new(0));
    let mut cache = Cache::default();
    let mut models = Models::new(&mut cache,&source);
    let c = java::parse(r#"package demo;
        import com.baomidou.mybatisplus.extension.plugins.pagination.dto.*;
        import demo.Page;
        @RestController class Reports {
            @PostMapping("/page") public void page(@RequestBody PageDTO<MissingDto> input) {}
        }"#).unwrap();
    assert!(schema::page_type(&c,"Page").is_none());
    let (doc,_) = api::build(&c,None,&mut models).unwrap();
    let fields = &doc["paths"]["/page"]["post"]["requestBody"]["content"]["application/json"]["schema"]["properties"];
    assert_eq!(fields.as_object().unwrap().len(),2);
    assert!(fields.get("current").is_some() && fields.get("size").is_some());
    assert_eq!(source.0.get(),0);
}

#[test]
fn blocks_feign_and_duplicate_routes() {
    assert!(java::parse("@FeignClient(name=\"x\") interface Client {}").is_err());
    assert!(java::parse("@FeignClient @RestController class Client {}").is_err());
    let c = java::parse("@RestController class C { @GetMapping String a(){} @GetMapping String b(){} }").unwrap();
    let mut cache = Cache::default();
    let source = Fixture(Cell::new(0));
    assert!(api::build(&c,None,&mut Models::new(&mut cache,&source)).unwrap_err().contains("重复"));
}

#[test]
fn refreshes_changed_source() {
    let mut cache = Cache::default();
    let original = cache.read("A.java","class A { int x; }".into()).unwrap();
    let same = cache.read("A.java","class A { int x; }".into()).unwrap();
    assert!(std::rc::Rc::ptr_eq(&original,&same));
    assert_eq!(cache.read("A.java","class A { long y; }".into()).unwrap().fields[0].name,"y");
}

const ROW: &str = r#"[{"enabled":true,"source":"biz","project":"15","module":"23","folder":"8","branch":"3","names":{"project":"Pack","module":"Produce","folder":"Orders","branch":"release"}}]"#;

#[test]
fn ambiguous_or_missing_destination_stops_upload() {
    let mut rows: Vec<Mapping> = serde_json::from_str(ROW).unwrap();
    assert!(destination(&rows,Some("other")).is_err());
    rows.append(&mut serde_json::from_str::<Vec<Mapping>>(ROW).unwrap());
    assert!(destination(&rows,Some("produce/biz")).is_err());
}

#[test]
fn upload_requires_confirmation_and_uses_selected_module() {
    let mock = MockHost::install().with_capabilities(&["project.read","editor.read","vcs.read","storage","secrets","net:api.apifox.com"]);
    host::storage::set(&config::key("/project"),ROW).unwrap();
    mock.set_secret("token","dummy");
    mock.open_editor("/project/biz/src/main/java/C.java","java",
        r#"@RestController class C { @GetMapping("/a") String a(){} @PostMapping("/b") void b(){} }"#,
        &[(0,30,0,30)]);
    mock.on_fetch(|r| {
        assert!(r.url.contains("/15/import-openapi"));
        let body: Value = serde_json::from_slice(r.body.as_ref().unwrap()).unwrap();
        let opts = &body["options"];
        assert_eq!(opts["moduleId"],23);
        assert_eq!(opts["targetBranchId"],3);
        assert_eq!(opts["targetEndpointFolderId"],8);
        assert_eq!(opts["deleteUnmatchedResources"],false);
        assert_eq!(opts["endpointOverwriteBehavior"],"KEEP_EXISTING");
        let doc: Value = serde_json::from_str(body["input"].as_str().unwrap()).unwrap();
        assert_eq!(doc["paths"].as_object().unwrap().len(),2);
        Ok(HttpResponse {status:200,headers:vec![],body:br#"{"data":{"counters":{"endpointCreated":2,"endpointUpdated":0,"endpointIgnored":0,"endpointFailed":0}}}"#.to_vec()})
    });
    let mut plugin = SyncPlugin::default();
    mock.answer_next_prompt(None);
    plugin.run_command("upload-class",&mock.invocation(),None).unwrap();
    assert!(mock.requests().is_empty());
    mock.answer_next_prompt(Some(&["ok"]));
    plugin.run_command("upload-class",&mock.invocation(),None).unwrap();
    assert_eq!(mock.requests().len(),1);
}


#[test]
fn token_test_needs_no_mapping_and_never_exports() {
    let mock = MockHost::install().with_capabilities(&["secrets","net:api.apifox.com"]);
    assert!(test_token().is_err());
    assert_eq!(mock.message_calls()[0].level, NotificationLevel::Error);
    assert!(mock.requests().is_empty());
    mock.set_secret("token","dummy");
    mock.on_fetch(|r| {
        assert_eq!(r.method,"GET");
        assert_eq!(r.url,"https://api.apifox.com/api/v1/user-projects");
        assert!(r.body.is_none());
        Ok(HttpResponse {status:200,headers:vec![],body:br#"{"success":true,"data":[]}"#.to_vec()})
    });
    test_token().unwrap();
    assert_eq!(mock.message_calls()[1].level, NotificationLevel::Info);
    assert!(mock.message_calls()[1].body.contains("0 个项目"));
    assert_eq!(mock.requests().len(),1);
}

#[test]
fn folder_list_includes_selected_branch_and_module() {
    let mock = MockHost::install().with_capabilities(&["secrets","net:api.apifox.com"]);
    mock.set_secret("token","dummy");
    mock.on_fetch(|r| {
        assert!(r.url.ends_with("/projects/15/api-folders?branchId=3&moduleId=23"));
        assert!(r.headers.iter().any(|(k,v)| k=="X-Branch-Id" && v=="3"));
        let data = json!({"success":true,"data":[{"id":0,"children":[{"id":7,"name":"Orders","children":[{"id":"8","name":"Read"}]}]},{"id":-1}]});
        Ok(HttpResponse {status:200,headers:vec![],body:data.to_string().into_bytes()})
    });
    let rows = config::list("api-folders",&json!({"project":"15","module":"23","branch":"3"})).unwrap();
    assert_eq!(rows.len(),2);
    assert_eq!(rows[1],json!({"id":"8","name":"Orders / Read","title":"Read"}));
    assert!(config::list("modules",&json!({"project":"15/other"})).is_err());
    assert_eq!(mock.requests().len(),1);
}

#[test]
fn mapping_storage_is_scoped_to_the_open_project() {
    let mock = MockHost::install().with_capabilities(&["storage","project.read"]);
    mock.set_setting("mappings",ROW);
    host::storage::set(&config::key("/first"),ROW).unwrap();
    assert_eq!(project_settings("/first").unwrap().rows[0].project,"15");
    assert!(project_settings("/second").unwrap().rows.is_empty());
}

#[test]
fn settings_open_dialog_and_receive_project_mapping() {
    use openidea_plugin::views::{Views,ViewEvent};

    let mock = MockHost::install().with_capabilities(&["project.read","vcs.read","storage","secrets"]);
    let workspace = config::key("/project");
    host::storage::set(&workspace,ROW).unwrap();
    let mut plugin = SyncPlugin::default();
    plugin.run_command("configure",&mock.invocation(),None).unwrap();
    assert_eq!(mock.revealed_views(),vec!["mapping"]);
    let init = json!({"op":"init","id":1});
    plugin.handle("mapping",ViewEvent::Message(init.to_string()),&mock.invocation()).unwrap();
    let messages = mock.view_messages();
    let reply: Value = serde_json::from_str(&messages[0].1).unwrap();
    assert_eq!(reply["data"]["workspace"],workspace);
    assert_eq!(reply["data"]["projectSettings"]["rows"][0]["module"],"23");
    let stale = json!({"op":"save","workspace":"other","id":2,"rows":[]});
    plugin.handle("mapping",ViewEvent::Message(stale.to_string()),&mock.invocation()).unwrap();
    assert!(mock.view_messages()[1].1.contains("当前项目已切换"));
    assert_eq!(project_settings("/project").unwrap().rows.len(),1);
}

#[test]
fn module_list_uses_controller_paths_without_feign_or_tests() {
    use openidea_plugin::views::{Views,ViewEvent};

    let mock = MockHost::install().with_capabilities(&["project.read"]);
    for path in ["biz/src/main/java/AController.java","biz/src/main/java/BController.java",
        "common/pom.xml","client/src/main/java/feign/CController.java","demo/src/test/java/DController.java"] {
        mock.add_file(path,"");
    }
    let msg = json!({"op":"local","workspace":config::key("/project"),"id":1});
    SyncPlugin::default().handle("mapping",ViewEvent::Message(msg.to_string()),&mock.invocation()).unwrap();
    let reply: Value = serde_json::from_str(&mock.view_messages()[0].1).unwrap();
    assert_eq!(reply["data"],json!(["biz"]));
}

#[test]
fn upload_only_current_method_with_workspace_strategy() {
    let mock = MockHost::install().with_capabilities(&["project.read","editor.read","vcs.read","storage","secrets","net:api.apifox.com"]);
    let rows: Value = serde_json::from_str(ROW).unwrap();
    let settings = json!({"rows":rows,"strategy":"AUTO_MERGE"});
    host::storage::set(&config::key("/project"),&settings.to_string()).unwrap();
    mock.set_secret("token","dummy");
    mock.open_editor("/project/biz/src/main/java/C.java","java",
        r#"@RestController class C { @GetMapping("/a") String a(){} @PostMapping("/b") MissingDto b(){} }"#,
        &[(0,30,0,30)]);
    mock.on_fetch(|r| {
        let body: Value = serde_json::from_slice(r.body.as_ref().unwrap()).unwrap();
        let doc: Value = serde_json::from_str(body["input"].as_str().unwrap()).unwrap();
        assert_eq!(doc["paths"].as_object().unwrap().len(),1);
        assert!(doc["paths"]["/a"]["get"].is_object());
        assert_eq!(body["options"]["endpointOverwriteBehavior"],"AUTO_MERGE");
        assert_eq!(body["options"]["deleteUnmatchedResources"],false);
        Ok(HttpResponse {status:200,headers:vec![],body:br#"{"data":{"counters":{"endpointCreated":0,"endpointUpdated":1,"endpointIgnored":0,"endpointFailed":0}}}"#.to_vec()})
    });
    mock.answer_next_prompt(Some(&["ok"]));
    SyncPlugin::default().run_command("upload",&mock.invocation(),None).unwrap();
    assert_eq!(mock.requests().len(),1);
}

#[test]
fn worktrees_share_project_settings_and_global_is_opt_in() {
    let mock = MockHost::install().with_capabilities(&["project.read","vcs.read","storage"]);
    let project = mock.invocation().project().unwrap();
    mock.set_vcs_remotes(&[("origin","git@code.example.org:team/pack.git")]);
    let first = scope::Scope::read(&project,"/first").unwrap();
    host::storage::set(&config::key("/first"),ROW).unwrap();
    let mut saved = first.settings("/first",false).unwrap();
    assert_eq!(saved.strategy,"KEEP_EXISTING");
    first.save(false,&saved).unwrap();
    mock.set_vcs_remotes(&[("origin","https://code.example.org/team/pack.git")]);
    let second = scope::Scope::read(&project,"/second").unwrap();
    assert_eq!(second.settings("/second",false).unwrap().rows[0].module,"23");
    saved.strategy="AUTO_MERGE".into();
    second.save(true,&saved).unwrap();
    assert!(scope::Scope::read(&project,"/first").unwrap().global);
    assert_eq!(first.settings("/first",false).unwrap().strategy,"KEEP_EXISTING");
    mock.set_vcs_remotes(&[("origin","https://code.example.org/other/pack.git")]);
    let other = scope::Scope::read(&project,"/third").unwrap();
    assert!(!other.global);
    assert!(other.settings("/third",false).unwrap().rows.is_empty());
    assert_eq!(other.settings("/third",true).unwrap().strategy,"AUTO_MERGE");
}

#[test]
fn linked_worktree_without_remote_uses_main_checkout() {
    let mock = MockHost::install().with_capabilities(&["project.read","vcs.read","storage"]);
    mock.add_file(".git","gitdir: G:/pack-mom/.git/worktrees/feature");
    let project = mock.invocation().project().unwrap();
    let scope = scope::Scope::read(&project,"/project").unwrap();
    assert_eq!(scope.repository,"G:/pack-mom");
}

#[test]
fn confirmation_shows_names_and_default_destinations() {
    let mut rows: Vec<Mapping> = serde_json::from_str(ROW).unwrap();
    let row = &mut rows[0];
    let text = config::describe(row,None).unwrap();
    assert_eq!(text,"项目  Pack\n分支  release\n模块  Produce\n目录  Orders");
    row.folder.clear();
    row.branch.clear();
    let text = config::describe(row,None).unwrap();
    assert!(text.contains("主分支") && text.contains("根目录"));
}

#[test]
fn partial_import_is_an_error() {
    assert!(report(json!({"data":{"counters":{"endpointCreated":1,"endpointUpdated":0,
        "endpointIgnored":0,"endpointFailed":0,"schemaFailed":1}}})).is_err());
    assert!(report(json!({})).is_err());
}

#[test]
fn matches_controller_title_and_creates_only_on_import() {
    let mock = MockHost::install().with_capabilities(&["secrets","net:api.apifox.com"]);
    mock.set_secret("token","dummy");
    mock.on_fetch(|r| {
        assert!(r.url.ends_with("/projects/15/api-folders?branchId=3&moduleId=23"));
        let data = json!({"data":[{"id":1,"name":"业务","children":[{"id":2,"name":"项目管理"},{"id":3,"name":"查询"}]},{"id":4,"name":"查询"}]});
        Ok(HttpResponse {status:200,headers:vec![],body:data.to_string().into_bytes()})
    });
    let c = java::parse("/** 项目管理\n * 第二行说明\n * @author A */ @RestController class C {}").unwrap();
    assert_eq!(c.folder,"项目管理");
    let tagged = java::parse(r#"package demo; @Tag(name="查询") @RestController class C {}"#).unwrap();
    let mut rows: Vec<Mapping> = serde_json::from_str(ROW).unwrap();
    let row = &mut rows[0];
    let mut doc = json!({"paths":{"/a":{"get":{},"post":{}}}});
    let mut opts = json!({});
    assert!(config::controller_folder(row,&c.folder,&mut opts,&mut doc).unwrap().is_none());
    row.folder.clear();
    assert!(config::controller_folder(row,"",&mut opts,&mut doc).unwrap().is_none());
    assert!(mock.requests().is_empty());
    let name = config::controller_folder(row,&c.folder,&mut opts,&mut doc).unwrap();
    assert_eq!(name.as_deref(),Some("业务 / 项目管理（自动匹配）"));
    assert_eq!(opts["targetEndpointFolderId"],2);
    assert!(doc["paths"]["/a"]["get"].get("x-apifox-folder").is_none());
    let mut opts = json!({});
    assert!(config::controller_folder(row,&tagged.folder,&mut opts,&mut doc).is_err());
    let created = config::controller_folder(row,"工单/维护",&mut opts,&mut doc).unwrap();
    assert!(created.unwrap().contains("新建"));
    assert!(opts.get("targetEndpointFolderId").is_none());
    for verb in ["get","post"] {
        assert_eq!(doc["paths"]["/a"][verb]["x-apifox-folder"],r"工单\/维护");
    }
}

#[test]
fn nested_rule_in_annotated_list_uses_the_enclosing_source() {
    let source = Fixture(Cell::new(0));
    let mut cache = Cache::default();
    let mut models = Models::new(&mut cache,&source);
    let c = java::parse(r#"package demo;
        @RestController class PushConfigController {
            @PostMapping("/save") public void save(@Valid @RequestBody DailyReportPushDto dto) {}
        }"#).unwrap();
    let (doc,_) = api::build(&c,None,&mut models).unwrap();
    let schemas = &doc["components"]["schemas"];
    let dto = &schemas["DailyReportPushDto"];
    assert_eq!(dto["required"],json!(["processList"]));
    let reference = "#/components/schemas/DailyReportPushDto_Rule";
    for field in ["processList","optionalList"] {
        assert_eq!(dto["properties"][field]["type"],"array");
        assert_eq!(dto["properties"][field]["items"]["$ref"],reference);
    }
    let rule = &schemas["DailyReportPushDto_Rule"];
    assert_eq!(rule["required"],json!(["projectCode"]));
    let fields = &rule["properties"];
    let desc = fields["projectCode"]["description"].as_str().unwrap();
    assert!(desc.contains("项目编号") && desc.contains("@Size(max=50)"));
    assert_eq!(fields["projectAlias"]["type"],"string");
    assert_eq!(fields["next"]["$ref"],reference);
    assert_eq!(fields["detail"]["$ref"],"#/components/schemas/DailyReportPushDto_Rule_Detail");
    assert_eq!(schemas["DailyReportPushDto_Rule_Detail"]["properties"]["id"]["format"],"int64");
    assert_eq!(source.0.get(),1);
}
