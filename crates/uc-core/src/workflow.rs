//! Statement-level control flow. Expressions are atomic and runtime traps
//! are not modeled. Nodes use source-local, one-based scalar positions.
use crate::semantic::{TypedExpressionKind, TypedFunction, TypedStatement, TypedStatementKind as Kind};

#[derive(Debug)]
pub struct Step {
    pub label: String,
    pub line: usize,
    pub column: usize,
    pub edges: Vec<(&'static str, usize)>,
}

struct Builder {
    nodes: Vec<Step>,
    base: usize,
}

impl Builder {
    fn push(&mut self, label: &str, pos: crate::diagnostic::Position, edges: Vec<(&'static str, usize)>) -> usize {
        self.nodes.push(Step { label: label.into(), line: pos.line - self.base, column: pos.column, edges });
        self.nodes.len() - 1
    }

    // Build backwards so a statement knows its continuation. Nested loops
    // replace both destinations and restore the outer ones on return.
    fn block(&mut self, body: &[TypedStatement], mut next: usize, jumps: Option<(usize, usize)>) -> usize {
        for statement in body.iter().rev() {
            let at = statement.span.start;
            next = match &statement.kind {
                Kind::If { then_branch, else_branch, .. } => {
                    let no = self.block(else_branch.as_deref().unwrap_or_default(), next, jumps);
                    let yes = self.block(then_branch, next, jumps);
                    self.push("if", at, vec![("true", yes), ("false", no)])
                }
                Kind::While { body, .. } | Kind::For { body, .. } => {
                    let head = self.push("while", at, Vec::new());
                    let start = self.block(body, head, Some((head, next)));
                    if let Kind::For { name, .. } = &statement.kind {
                        self.nodes[head].label = format!("next {name}");
                        self.nodes[head].edges = vec![("item", start), ("done", next)];
                        self.push("evaluate iterable", at, vec![("next", head)])
                    } else {
                        self.nodes[head].edges = vec![("true", start), ("false", next)];
                        head
                    }
                }
                Kind::Return(_) => self.push("return", at, vec![("exit", 0)]),
                Kind::Break => self.push("break", at, vec![("leave", jumps.expect("checked loop").1)]),
                Kind::Continue => self.push("continue", at, vec![("repeat", jumps.expect("checked loop").0)]),
                Kind::Let { name, .. } => self.push(&format!("let {name}"), at, vec![("next", next)]),
                Kind::Assignment { name, .. } => self.push(&format!("set {name}"), at, vec![("next", next)]),
                Kind::Call(expr) => {
                    let label = match &expr.kind {
                        TypedExpressionKind::Call { name, .. } => format!("call {name}"),
                        _ => "call".into(),
                    };
                    self.push(&label, at, vec![("next", next)])
                }
            };
        }
        next
    }
}

pub(crate) fn build(function: &TypedFunction, base: usize) -> Vec<Step> {
    let mut builder = Builder { nodes: Vec::new(), base };
    builder.push("exit", function.name_span.start, vec![]);
    let start = builder.block(&function.body, 0, None);
    builder.push("entry", function.name_span.start, vec![("next", start)]);
    let nodes = builder.nodes;
    // Keep source order even for loop heads allocated before their bodies.
    let mut order: Vec<_> = (1..nodes.len()-1).collect();
    order.reverse();
    order.sort_by_key(|&i| (nodes[i].line, nodes[i].column));
    order.insert(0, nodes.len()-1);
    order.push(0);
    let mut ids = vec![0; nodes.len()];
    for (id, &index) in order.iter().enumerate() { ids[index] = id; }
    let mut slots: Vec<_> = nodes.into_iter().map(Some).collect();
    order.into_iter().map(|index| {
        let mut step = slots[index].take().unwrap();
        for (_, to) in &mut step.edges { *to = ids[*to]; }
        step
    }).collect()
}

#[cfg(test)]
mod tests {
    use crate::{SourceUnit, Target, project_graph_with_flow};

    #[test]
    fn loop_jumps_branches_and_returns_use_the_correct_continuation() {
        let sources = [
            SourceUnit { path:"a.uc".into(), source:"// 🐾\n".into() },
            SourceUnit { path:"b.uc".into(), source:concat!(
                "fn main() {\n",
                "  for i in [1,2] {\n",
                "    while (i == 1) { if (i == 2) { break; } else { continue; } }\n",
                "    if (i == 2) { continue; }\n",
                "    break;\n",
                "  }\n",
                "  if (true) { return; }\n",
                "  print(1);\n",
                "}"
            ).into() }
        ];
        let graph = project_graph_with_flow(&sources, false, Target::Python, Some("main")).unwrap();
        let (_, steps) = graph.workflow.unwrap();
        assert_eq!(steps[1].line, 2);
        assert_eq!(steps[1].label, "evaluate iterable");
        assert_eq!(steps[2].edges, [("item",3),("done",10)]);
        assert_eq!(steps[3].edges, [("true",4),("false",7)]);
        assert_eq!(steps[4].edges, [("true",5),("false",6)]);
        assert_eq!(steps[5].edges, [("leave",7)]);
        assert_eq!(steps[6].edges, [("repeat",3)]);
        assert_eq!(steps[8].edges, [("repeat",2)]);
        assert_eq!(steps[9].edges, [("leave",10)]);
        assert_eq!(steps[10].edges, [("true",11),("false",12)]);
        assert_eq!(steps[11].edges, [("exit",13)]);
        assert_eq!(steps[12].label, "call print");
        assert!(steps[13].edges.is_empty());
    }
}
