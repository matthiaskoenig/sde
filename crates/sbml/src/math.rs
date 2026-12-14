use roxmltree::Node;
use sde_core::Error;

use super::{MATH, invalid};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Binding {
    Constant(f64),
    State { index: usize, scale: f64 },
}

#[derive(Debug)]
pub(crate) enum Expr {
    Constant(f64),
    State(usize, f64),
    Time,
    Apply(Op, Vec<Expr>),
}

#[derive(Debug)]
pub(crate) enum Op {
    Add,
    Multiply,
    Subtract,
    Divide,
    Power,
    Root,
    Exp,
    Ln,
    Abs,
    Sin,
    Cos,
}

impl Expr {
    pub(crate) fn evaluate(&self, t: f64, state: &[f64]) -> Result<f64, Error> {
        let value = match self {
            Self::Constant(value) => *value,
            Self::State(index, scale) => state[*index] * scale,
            Self::Time => t,
            Self::Apply(op, args) => {
                let first = args[0].evaluate(t, state)?;
                let rest = &args[1..];
                match op {
                    Op::Add => rest
                        .iter()
                        .try_fold(first, |v, e| e.evaluate(t, state).map(|w| v + w))?,
                    Op::Multiply => rest
                        .iter()
                        .try_fold(first, |v, e| e.evaluate(t, state).map(|w| v * w))?,
                    Op::Subtract if rest.is_empty() => -first,
                    Op::Subtract => first - rest[0].evaluate(t, state)?,
                    Op::Divide => first / rest[0].evaluate(t, state)?,
                    Op::Power => first.powf(rest[0].evaluate(t, state)?),
                    Op::Root => first.sqrt(),
                    Op::Exp => first.exp(),
                    Op::Ln => first.ln(),
                    Op::Abs => first.abs(),
                    Op::Sin => first.sin(),
                    Op::Cos => first.cos(),
                }
            }
        };
        if !value.is_finite() {
            return Err(invalid("non-finite MathML expression result"));
        }
        Ok(value)
    }
}

fn token<'a>(node: Node<'a, '_>) -> Result<&'a str, Error> {
    let mut parts = node.children().filter(Node::is_text);
    let text = parts.next().and_then(|n| n.text()).unwrap_or("").trim();
    if text.is_empty() || parts.next().is_some() {
        return Err(invalid("empty or split MathML token"));
    }
    Ok(text)
}

pub(crate) fn parse(
    node: Node<'_, '_>,
    scope: &dyn Fn(&str) -> Option<Binding>,
) -> Result<Expr, Error> {
    let mut budget = 8192;
    build(node, scope, 0, &mut budget)
}

fn build(
    node: Node<'_, '_>,
    scope: &dyn Fn(&str) -> Option<Binding>,
    depth: usize,
    budget: &mut usize,
) -> Result<Expr, Error> {
    if depth > 64 || *budget == 0 {
        return Err(invalid("MathML expression exceeds depth or size limit"));
    }
    *budget -= 1;
    if node.tag_name().namespace() != Some(MATH) {
        return Err(invalid("coefficient expressions require MathML namespace"));
    }
    let children: Vec<_> = node.children().filter(Node::is_element).collect();
    let name = node.tag_name().name();
    for attr in node.attributes() {
        match (name, attr.name(), attr.namespace()) {
            ("cn", "type", None) | ("cn", "units", Some(super::CORE | super::CORE_V1)) => {}
            ("csymbol", "definitionURL", None) => {}
            ("csymbol", "encoding", None) if attr.value() == "text" => {}
            _ => {
                return Err(invalid(format!(
                    "unsupported MathML attribute {} on {name}",
                    attr.name()
                )));
            }
        }
    }
    if !matches!(name, "ci" | "cn" | "csymbol") {
        super::structure::reject_text(node)?;
    }
    match name {
        "math" if depth == 0 => {
            if children.len() != 1 {
                return Err(invalid("MathML math requires exactly one expression"));
            }
            build(children[0], scope, depth + 1, budget)
        }
        "cn" => {
            if !children.is_empty()
                || !matches!(node.attribute("type"), None | Some("real" | "integer"))
            {
                return Err(invalid(
                    "only plain real and integer MathML numbers are supported",
                ));
            }
            let text = token(node)?;
            if node.attribute("type") == Some("integer") && text.parse::<i32>().is_err() {
                return Err(invalid("invalid MathML integer"));
            }
            let value: f64 = text.parse().map_err(|_| invalid("invalid MathML number"))?;
            if !value.is_finite() {
                return Err(invalid("MathML number must be finite"));
            }
            Ok(Expr::Constant(value))
        }
        "ci" if children.is_empty() => {
            let id = token(node)?;
            match scope(id) {
                Some(Binding::Constant(value)) => Ok(Expr::Constant(value)),
                Some(Binding::State { index, scale }) => Ok(Expr::State(index, scale)),
                None => Err(invalid(format!("unknown MathML identifier: {id}"))),
            }
        }
        "csymbol"
            if children.is_empty()
                && node.attribute("definitionURL")
                    == Some("http://www.sbml.org/sbml/symbols/time") =>
        {
            token(node)?;
            Ok(Expr::Time)
        }
        "csymbol" => Err(invalid(format!(
            "unsupported MathML csymbol: {}",
            node.attribute("definitionURL").unwrap_or("unknown")
        ))),
        "pi" if children.is_empty() => Ok(Expr::Constant(std::f64::consts::PI)),
        "exponentiale" if children.is_empty() => Ok(Expr::Constant(std::f64::consts::E)),
        "apply" => {
            let Some(operator) = children.first() else {
                return Err(invalid("empty MathML apply"));
            };
            if operator.has_tag_name((MATH, "csymbol")) {
                return Err(invalid(format!(
                    "unsupported MathML operator: {}",
                    operator.attribute("definitionURL").unwrap_or("csymbol")
                )));
            }
            super::structure::reject_text(*operator)?;
            if operator.tag_name().namespace() != Some(MATH)
                || operator.children().any(|n| n.is_element())
                || operator.attributes().len() != 0
            {
                return Err(invalid("invalid MathML operator"));
            }
            let (op, minimum, maximum) = match operator.tag_name().name() {
                "plus" => (Op::Add, 1, usize::MAX),
                "times" => (Op::Multiply, 1, usize::MAX),
                "minus" => (Op::Subtract, 1, 2),
                "divide" => (Op::Divide, 2, 2),
                "power" => (Op::Power, 2, 2),
                "root" => (Op::Root, 1, 1),
                "exp" => (Op::Exp, 1, 1),
                "ln" => (Op::Ln, 1, 1),
                "abs" => (Op::Abs, 1, 1),
                "sin" => (Op::Sin, 1, 1),
                "cos" => (Op::Cos, 1, 1),
                other => return Err(invalid(format!("unsupported MathML operator: {other}"))),
            };
            let count = children.len() - 1;
            if count < minimum || count > maximum {
                return Err(invalid("wrong number of MathML operator arguments"));
            }
            let args = children[1..]
                .iter()
                .map(|n| build(*n, scope, depth + 1, budget))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Expr::Apply(op, args))
        }
        other => Err(invalid(format!("unsupported MathML expression: {other}"))),
    }
}
