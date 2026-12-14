//! Workspace-owned plain text with stable identity and stale-edit protection.
use super::Workspace;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct WorkspaceContextText {
    pub id: Uuid,
    pub name: String,
    pub content: String,
}

impl Workspace {
    pub fn add_context(&mut self) -> WorkspaceContextText {
        let mut name = "新建上下文".to_owned();
        let mut number = 2;
        while self.contexts.iter().any(|context| context.name == name) {
            name = format!("新建上下文 {number}");
            number += 1;
        }
        let context = WorkspaceContextText {
            id: Uuid::new_v4(),
            name,
            content: String::new(),
        };
        self.contexts.push(context.clone());
        context
    }

    pub fn update_context(
        &mut self,
        expected: &WorkspaceContextText,
        name: &str,
        content: &str,
    ) -> Result<WorkspaceContextText, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("上下文名称不能为空。".into());
        }
        let context = self
            .contexts
            .iter_mut()
            .find(|context| context.id == expected.id)
            .ok_or("这条上下文已删除，请重新选择。")?;
        if context != expected {
            return Err("这条上下文已在其他位置修改，请重新加载后再编辑。".into());
        }
        context.name = name.to_owned();
        context.content = content.to_owned();
        Ok(context.clone())
    }

    pub fn remove_context(&mut self, expected: &WorkspaceContextText) -> Result<(), String> {
        let index = self
            .contexts
            .iter()
            .position(|context| context.id == expected.id)
            .ok_or("这条上下文已删除，请重新选择。")?;
        if &self.contexts[index] != expected {
            return Err("这条上下文已在其他位置修改，请重新加载后再删除。".into());
        }
        self.contexts.remove(index);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
