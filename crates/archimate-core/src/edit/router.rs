//! A view's connection router (story 90f): Archi's `ConnectionRouterAction` / `ConnectionRouterTypeCommand`
//! ("Connection Router", an `EObjectFeatureCommand` on `connectionRouterType`: 0 = manual (bendpoints),
//! 2 = Manhattan; 1, shortest path, is no longer offered). Drawing: `crate::manhattan`.

use super::*;

impl Editor {
    /// Manhattan (`true`) or manual routing for the connections of view `view`; one undo step.
    pub(crate) fn cmd_set_connection_router(&mut self, view: &str, manhattan: bool) -> Result<(), EditError> {
        let d = self.diagram(view)?;
        let value = manhattan.then(|| crate::manhattan::ROUTER_MANHATTAN.to_string());
        let old = d.common.extra_attrs.iter().find(|(k, _)| k == "connectionRouterType").map(|(_, v)| v.clone());
        // Unknown types read as manual (`ConnectionRouterAction.update`); 0 is not written (EMF default).
        let current_manhattan = old.as_deref() == Some(crate::manhattan::ROUTER_MANHATTAN);
        if current_manhattan == manhattan && (manhattan || old.is_none()) {
            return Err(EditError::Empty);
        }
        self.commit("Connection Router", vec![Op::SetAttr { id: view.to_string(), key: "connectionRouterType".into(), value }])
    }
}
