//! Platform bindings with the exact XML tag location.
use quick_xml::{events::Event, Reader};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub kind: &'static str,
    pub owner_category: String,
    pub owner_name: String,
    pub trigger: String,
    pub module: String,
    pub method: String,
    pub file: String,
    pub line: u32,
}

#[derive(Default)]
struct Frame {
    name: String,
    attr: String,
    line: u32,
}

/// Parse only platform binding elements, keeping the line of the opening tag.
pub fn parse_xml(
    text: &str,
    file: &str,
    kind: &'static str,
    owner: &str,
    module: &str,
) -> Vec<Binding> {
    let mut reader = Reader::from_str(text);
    reader.config_mut().trim_text(true);
    let mut stack: Vec<Frame> = Vec::new();
    let mut out = Vec::new();
    let mut offset = 0usize;
    let mut line = 1u32;
    let mut subscription_event = String::new();
    loop {
        let start = reader.buffer_position() as usize;
        line += text.as_bytes()[offset..start]
            .iter()
            .filter(|c| **c == b'\n')
            .count() as u32;
        offset = start;
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                let attr = e
                    .attributes()
                    .flatten()
                    .find(|a| a.key.as_ref() == b"name")
                    .and_then(|a| a.unescape_value().ok().map(|v| v.into_owned()))
                    .unwrap_or_default();
                let end = reader.buffer_position() as usize;
                let tag = text.as_bytes()[start..end]
                    .iter()
                    .position(|b| *b == b'<')
                    .unwrap_or(0);
                let tag_line = line
                    + text.as_bytes()[start..start + tag]
                        .iter()
                        .filter(|b| **b == b'\n')
                        .count() as u32;
                stack.push(Frame {
                    name,
                    attr,
                    line: tag_line,
                });
            }
            Ok(Event::End(_)) => {
                stack.pop();
            }
            Ok(Event::Text(t)) => {
                let Some(frame) = stack.last() else { continue };
                let parent = stack
                    .iter()
                    .rev()
                    .nth(1)
                    .map(|f| f.name.as_str())
                    .unwrap_or("");
                let accepted = match kind {
                    "form" => {
                        (frame.name == "Event" && parent == "Events")
                            || (frame.name == "Action" && parent == "Command")
                    }
                    "web_service" => {
                        frame.name == "ProcedureName" && stack.iter().any(|f| f.name == "Operation")
                    }
                    "http_service" => {
                        frame.name == "Handler" && stack.iter().any(|f| f.name == "Method")
                    }
                    "event_subscription" => frame.name == "Handler" && parent == "Properties",
                    "scheduled_job" => frame.name == "MethodName" && parent == "Properties",
                    _ => false,
                };
                let Ok(value) = t.unescape() else { continue };
                let value = value.trim();
                if !accepted {
                    if kind == "event_subscription"
                        && frame.name == "Event"
                        && parent == "Properties"
                    {
                        subscription_event = value.to_string();
                    }
                    if frame.name == "Name" && parent == "Properties" {
                        if let Some(container) = stack
                            .iter_mut()
                            .rev()
                            .find(|f| matches!(f.name.as_str(), "Operation" | "Method"))
                        {
                            container.attr = value.to_string();
                        }
                    }
                    continue;
                }
                if value.is_empty() {
                    continue;
                }
                let (module, method) = if matches!(kind, "event_subscription" | "scheduled_job") {
                    let parts: Vec<_> = value.split('.').collect();
                    if parts.len() != 3 || !parts[0].eq_ignore_ascii_case("CommonModule") {
                        continue;
                    }
                    (
                        format!("CommonModules/{}/Ext/Module.bsl", parts[1]),
                        parts[2].to_string(),
                    )
                } else {
                    (module.to_string(), value.to_string())
                };
                let category = match kind {
                    "form" => "Forms",
                    "web_service" => "WebServices",
                    "http_service" => "HTTPServices",
                    "event_subscription" => "EventSubscriptions",
                    _ => "ScheduledJobs",
                };
                out.push(Binding {
                    kind,
                    owner_category: category.into(),
                    owner_name: owner.into(),
                    trigger: if kind == "event_subscription" {
                        subscription_event.clone()
                    } else if kind == "scheduled_job" {
                        value.to_string()
                    } else if kind == "form" && frame.name == "Event" {
                        frame.attr.clone()
                    } else {
                        stack
                            .iter()
                            .rev()
                            .find(|f| matches!(f.name.as_str(), "Command" | "Operation" | "Method"))
                            .map(|f| f.attr.clone())
                            .unwrap_or_default()
                    },
                    module,
                    method,
                    file: file.into(),
                    line: frame.line,
                });
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

/// Only events supplied by the platform for object modules, in both languages.
pub fn predefined(name: &str, module_type: &str, category: &str) -> bool {
    let name = name.to_lowercase();
    let event = name.as_str();
    if module_type == "RecordSetModule" {
        return matches!(
            event,
            "передзаписью" | "beforewrite" | "призаписи" | "onwrite"
        );
    }
    if module_type != "ObjectModule" {
        return false;
    }
    if matches!(event, "обработкапроверкизаполнения" | "fillcheckprocessing")
    {
        return true;
    }
    if category == "Reports" {
        return matches!(event, "прикомпоновкерезультата" | "oncomposeresult");
    }
    if category == "DataProcessors" {
        return false;
    }
    if category == "Documents"
        && matches!(
            event,
            "обработкапроведения"
                | "posting"
                | "обработкаудаленияпроведения"
                | "undoposting"
                | "приустановкеновогономера"
                | "onsetnewnumber"
        )
    {
        return true;
    }
    if category == "Catalogs" && matches!(event, "приустановкеновогокода" | "onsetnewcode")
    {
        return true;
    }
    matches!(
        event,
        "передзаписью"
            | "beforewrite"
            | "призаписи"
            | "onwrite"
            | "передудалением"
            | "beforedelete"
            | "обработказаполнения"
            | "filling"
            | "прикопировании"
            | "oncopy"
            | "обработкаформированияповерсииисторииданных"
            | "generatefromdatahistoryversionprocessing"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn xml_binding_types_and_lines() {
        for (kind, xml, method, expected) in [
          ("form", "<Form>\n<Events>\n<Event name=\"OnOpen\">Open</Event>\n</Events>\n<Commands><Command><Action>Run</Action></Command></Commands></Form>", "Open", 3),
          ("web_service", "<Service>\n<Operation><ProcedureName>Run</ProcedureName></Operation></Service>", "Run", 2),
          ("http_service", "<Service>\n<Method><Handler>Run</Handler></Method></Service>", "Run", 2),
          ("event_subscription", "<Root>\n<Properties><Handler>CommonModule.A.Run</Handler></Properties></Root>", "Run", 2),
          ("scheduled_job", "<Root>\n<Properties><MethodName>CommonModule.A.Run</MethodName></Properties></Root>", "Run", 2),
        ] {
          let b = parse_xml(xml, "x.xml", kind, "X", "M");
          assert_eq!(b[0].method, method); assert_eq!(b[0].line, expected);
          if kind == "form" { assert_eq!(b[1].method, "Run"); assert_eq!(b[1].line, 5); }
        }
    }
    #[test]
    fn object_events_are_scoped() {
        assert!(predefined("ПередЗаписью", "ObjectModule", "Catalogs"));
        assert!(predefined(
            "BeforeWrite",
            "RecordSetModule",
            "InformationRegisters"
        ));
        assert!(!predefined("ПередЗаписью", "ManagerModule", "Catalogs"));
        assert!(!predefined("OwnMethod", "ObjectModule", "Catalogs"));
        assert!(predefined(
            "ПриКомпоновкеРезультата",
            "ObjectModule",
            "Reports"
        ));
        assert!(predefined("OnComposeResult", "ObjectModule", "Reports"));
        assert!(!predefined("OnComposeResult", "ObjectModule", "Catalogs"));
        assert!(predefined(
            "FillCheckProcessing",
            "ObjectModule",
            "DataProcessors"
        ));
        assert!(predefined(
            "ОбработкаУдаленияПроведения",
            "ObjectModule",
            "Documents"
        ));
        assert!(!predefined("OnStart", "ObjectModule", "Catalogs"));
        assert!(!predefined("BeforeWrite", "ObjectModule", "Reports"));
    }
}
