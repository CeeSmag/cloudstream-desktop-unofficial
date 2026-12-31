//! The plugin's scripts in its pages, and its objects that pages call.

use std::rc::Rc;

use core_model::PageEvent;
use windows_webview::WebViewHost;

use super::gate::{ScriptOut, Trust};
use super::tab::TabCore;

impl TabCore {
    /// Runs the scripts that wait, as soon as it is known whose page is there.
    pub(super) fn run_scripts(self: &Rc<Self>, host: &WebViewHost) {
        while self.gate.trust() != Trust::Unknown {
            let next = self.scripts.borrow_mut().pop_front();
            let Some((call, script)) = next else {
                return;
            };
            self.evaluate(host, call, &script);
        }
    }

    fn evaluate(self: &Rc<Self>, host: &WebViewHost, call: u64, script: &str) {
        if self.gate.trust() == Trust::Barred {
            return self.answer(call, None);
        }
        let sent = self.gate.send_script();
        let core = Rc::clone(self);
        let asked = host.webview().execute_script(script, move |result| {
            core.script_is_back(sent, call, result.ok());
        });
        if let Err(error) = asked {
            tracing::warn!(%error, page = self.page, "a plugin's page did not take a script");
            self.script_is_back(sent, call, None);
        }
    }

    fn script_is_back(self: &Rc<Self>, script: ScriptOut, call: u64, value: Option<String>) {
        let may_have_it = self.gate.script_is_back(script);
        self.answer(call, value.filter(|_| may_have_it));
    }

    fn answer(&self, call: u64, value: Option<String>) {
        if call != 0 {
            self.send(&PageEvent::Evaluated {
                page: self.page,
                call,
                value: value.unwrap_or_else(|| "null".to_owned()),
            });
        }
    }

    /// The object is there before the scripts of the pages loaded from now on, as on Android. Its
    /// methods return nothing: the plugin's answer cannot be waited for.
    pub(super) fn expose(
        self: &Rc<Self>,
        host: &WebViewHost,
        object: String,
        methods: &[String],
    ) -> windows_webview::Result<()> {
        let quoted = |value: &dyn std::fmt::Display| serde_json::Value::from(value.to_string());
        let methods: Vec<_> = methods.iter().map(|name| quoted(name)).collect();
        let script = EXPOSE
            .replace("OBJECT", &quoted(&object).to_string())
            .replace("METHODS", &serde_json::Value::from(methods).to_string());
        self.objects.borrow_mut().push(object);
        self.steps.set(self.steps.get() + 1);
        let core = Rc::clone(self);
        host.webview()
            .add_script_to_execute_on_document_created(&script, move |result| {
                if let Err(error) = result {
                    tracing::warn!(%error, "could not give a page its object");
                }
                core.step_is_done();
            })
    }
}

const EXPOSE: &str = "(() => {
  const object = {};
  for (const method of METHODS) {
    object[method] = (...values) => {
      const plain = values.map((value) => value === undefined ? null : value);
      window.chrome.webview.postMessage({object: OBJECT, method, arguments: plain});
    };
  }
  window[OBJECT] = object;
})()";
