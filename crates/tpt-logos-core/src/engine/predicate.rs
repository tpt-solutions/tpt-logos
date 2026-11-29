//! Translation of Rust predicate expressions into SMT-LIB terms.
//!
//! Supported grammar (deliberately close to what refinement predicates look
//! like in practice):
//!
//! * integer literals, boolean literals and named constants,
//! * `+ - *`, unary `-`,
//! * `== != < <= > >=`, `&& || !`,
//! * `min`, `max`, `abs`, `clamp` calls,
//! * `.len()` / `.capacity()` / `.count()` and field access lowered to integer
//!   symbols,
//! * `if cond { a } else { b }` as an SMT `ite`.
//!
//! `/`, `%` and `as` casts are deliberately rejected. Rust truncates signed
//! division toward zero and casts truncate/sign-extend, while SMT `div`/`mod`
//! are Euclidean and a cast cannot be treated as a no-op. Rejecting them keeps
//! the translation sound; modelling them exactly is tracked separately.
//!
//! Everything else is rejected with a precise message instead of being guessed
//! at. Verification is fail-closed: unsupported syntax cannot become a proof.

use std::collections::BTreeMap;
use std::fmt;

use proc_macro2::Span;
use quote::ToTokens;
use syn::spanned::Spanned;
use syn::{BinOp, Expr, Lit, Member, UnOp};

use crate::consts::ConstResolver;
use crate::engine::smt::Sort;

/// A lowered term and its SMT sort.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Term {
    pub text: String,
    pub sort: Sort,
}

impl Term {
    fn int(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            sort: Sort::Int,
        }
    }

    fn boolean(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            sort: Sort::Bool,
        }
    }
}

/// An arithmetic subexpression whose value must stay inside its Rust type.
///
/// `text` is the SMT-LIB term, `source` is the original Rust fragment for
/// diagnostics, and `span` points at the subexpression.
#[derive(Clone, Debug)]
pub struct Intermediate {
    pub text: String,
    pub source: String,
    pub span: Span,
}

/// A lowering failure. Messages are written for the person reading a
/// `compile_error!` in their editor, and the span points at the offending
/// subexpression so the caret lands on the actual problem.
#[derive(Clone, Debug)]
pub struct LowerError {
    pub message: String,
    pub span: Span,
}

impl LowerError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            span: Span::call_site(),
        }
    }

    fn unsupported(expr: &Expr, why: &str) -> Self {
        Self {
            message: format!(
                "cannot translate `{}` into SMT: {why}",
                expr_to_string(expr)
            ),
            span: expr.span(),
        }
    }
}

impl fmt::Display for LowerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for LowerError {}

/// Render a Rust expression compactly for diagnostics.
pub fn expr_to_string(expr: &Expr) -> String {
    let text = expr.to_token_stream().to_string();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Lowers expressions and records every free variable that must be declared.
pub struct Lowerer<'a> {
    consts: &'a ConstResolver,
    vars: BTreeMap<String, Sort>,
    bindings: BTreeMap<String, Term>,
    tracking: bool,
    /// Depth of boolean (condition) context. Arithmetic in a condition is not
    /// part of the function's value, so its type need not match the return type.
    suppressed: u32,
    tracked: Vec<Intermediate>,
}

impl<'a> Lowerer<'a> {
    pub fn new(consts: &'a ConstResolver) -> Self {
        Self {
            consts,
            vars: BTreeMap::new(),
            bindings: BTreeMap::new(),
            tracking: false,
            suppressed: 0,
            tracked: Vec::new(),
        }
    }

    /// Lower an expression and collect every arithmetic subexpression.
    ///
    /// The returned list is in evaluation order, so the whole expression is the
    /// last entry. Callers use the entries to prove that each intermediate
    /// result fits its Rust type, not just the final value.
    pub fn lower_tracked(
        &mut self,
        expr: &Expr,
    ) -> Result<(Term, Vec<Intermediate>), LowerError> {
        self.tracking = true;
        self.tracked.clear();
        let result = self.lower(expr);
        self.tracking = false;
        let tracked = std::mem::take(&mut self.tracked);
        Ok((result?, tracked))
    }

    fn record_intermediate(&mut self, term: &Term, expr: &Expr) {
        if self.tracking && self.suppressed == 0 && term.sort == Sort::Int {
            self.tracked.push(Intermediate {
                text: term.text.clone(),
                source: expr_to_string(expr),
                span: expr.span(),
            });
        }
    }

    /// Run `f` in boolean context: arithmetic inside it does not contribute to
    /// the function's return value, so it is not tracked.
    fn with_suppressed<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        self.suppressed += 1;
        let result = f(self);
        self.suppressed -= 1;
        result
    }

    /// Bind a name (for example `result`) to an already-lowered term.
    pub fn bind(&mut self, name: impl Into<String>, term: Term) {
        self.bindings.insert(name.into(), term);
    }

    /// Free variables discovered so far, sorted by name.
    pub fn variables(&self) -> impl Iterator<Item = (&str, Sort)> {
        self.vars.iter().map(|(name, sort)| (name.as_str(), *sort))
    }

    /// Declare all discovered variables on a query.
    pub fn apply_declarations(&self, query: &mut crate::engine::smt::SmtQuery) {
        for (name, sort) in &self.vars {
            query.declare(name.clone(), *sort);
        }
    }

    /// Lower an expression expected to be a boolean predicate.
    pub fn lower_predicate(&mut self, expr: &Expr) -> Result<String, LowerError> {
        let term = self.lower(expr)?;
        match term.sort {
            Sort::Bool => Ok(term.text),
            Sort::Int => Err(LowerError::unsupported(
                expr,
                "expected a boolean predicate, but the expression is arithmetic",
            )),
        }
    }

    /// Lower an expression of any supported sort.
    pub fn lower(&mut self, expr: &Expr) -> Result<Term, LowerError> {
        match expr {
            Expr::Paren(paren) => self.lower(&paren.expr),
            Expr::Group(group) => self.lower(&group.expr),
            Expr::Reference(reference) => self.lower(&reference.expr),
            Expr::Cast(_) => Err(LowerError::unsupported(
                expr,
                "`as` casts are not modelled: Rust casts truncate or sign-extend, so treating \
                 a cast as a no-op would be unsound. Remove the cast, or move it outside the \
                 predicate",
            )),
            Expr::Lit(lit) => self.lower_lit(&lit.lit, expr),
            Expr::Path(path) => self.lower_path(path, expr),
            Expr::Unary(unary) => self.lower_unary(unary, expr),
            Expr::Binary(binary) => self.lower_binary(binary, expr),
            Expr::Call(call) => self.lower_call(call, expr),
            Expr::MethodCall(method) => self.lower_method_call(method, expr),
            Expr::Field(field) => self.lower_field(field, expr),
            Expr::If(if_expr) => {
                let condition =
                    self.with_suppressed(|lowerer| lowerer.lower_predicate(&if_expr.cond))?;
                let then_term = self.lower_block_tail(&if_expr.then_branch, expr)?;
                let Some((_, else_expr)) = &if_expr.else_branch else {
                    return Err(LowerError::unsupported(
                        expr,
                        "`if` without an `else` branch has no SMT equivalent",
                    ));
                };
                let else_term = self.lower(else_expr)?;
                if then_term.sort != else_term.sort {
                    return Err(LowerError::unsupported(
                        expr,
                        "`if` branches have different sorts",
                    ));
                }
                let term = Term {
                    text: format!("(ite {} {} {})", condition, then_term.text, else_term.text),
                    sort: then_term.sort,
                };
                self.record_intermediate(&term, expr);
                Ok(term)
            }
            Expr::Block(block) => {
                let Some(syn::Stmt::Expr(tail, None)) = block.block.stmts.last() else {
                    return Err(LowerError::unsupported(
                        expr,
                        "only a block with a single tail expression is supported",
                    ));
                };
                if block.block.stmts.len() != 1 {
                    return Err(LowerError::unsupported(
                        expr,
                        "blocks with statements are not modelled",
                    ));
                }
                self.lower(tail)
            }
            Expr::Index(_) => Err(LowerError::unsupported(
                expr,
                "indexing and arrays are not modelled by the integer engine",
            )),
            Expr::Array(_) | Expr::Tuple(_) | Expr::Struct(_) | Expr::Range(_) => Err(
                LowerError::unsupported(expr, "aggregate values are not modelled"),
            ),
            Expr::Macro(_) => Err(LowerError::unsupported(
                expr,
                "macro invocations are not expanded by the predicate parser",
            )),
            Expr::Assign(_)
            | Expr::Await(_)
            | Expr::Async(_)
            | Expr::Break(_)
            | Expr::Closure(_)
            | Expr::Const(_)
            | Expr::Continue(_)
            | Expr::ForLoop(_)
            | Expr::Infer(_)
            | Expr::Let(_)
            | Expr::Loop(_)
            | Expr::Match(_)
            | Expr::Return(_)
            | Expr::Try(_)
            | Expr::TryBlock(_)
            | Expr::Unsafe(_)
            | Expr::While(_)
            | Expr::Yield(_)
            | Expr::Verbatim(_) => Err(LowerError::unsupported(
                expr,
                "statement-like or control-flow expressions are not supported in predicates",
            )),
            _ => Err(LowerError::unsupported(expr, "unsupported expression")),
        }
    }

    fn lower_block_tail(&mut self, block: &syn::Block, expr: &Expr) -> Result<Term, LowerError> {
        match block.stmts.last() {
            Some(syn::Stmt::Expr(tail, None)) if block.stmts.len() == 1 => self.lower(tail),
            _ => Err(LowerError::unsupported(
                expr,
                "`if` branches must be a single tail expression",
            )),
        }
    }

    fn lower_lit(&mut self, lit: &Lit, expr: &Expr) -> Result<Term, LowerError> {
        match lit {
            Lit::Int(int) => {
                if let Ok(value) = int.base10_parse::<i128>() {
                    Ok(Term::int(value.to_string()))
                } else {
                    let digits = int.base10_digits().replace('_', "");
                    if digits.chars().all(|c| c.is_ascii_digit()) {
                        Ok(Term::int(digits))
                    } else {
                        Err(LowerError::unsupported(
                            expr,
                            "integer literal out of range",
                        ))
                    }
                }
            }
            Lit::Bool(value) => Ok(Term::boolean(if value.value { "true" } else { "false" })),
            Lit::Float(_) => Err(LowerError::unsupported(
                expr,
                "floating-point arithmetic is not modelled; use integer predicates",
            )),
            _ => Err(LowerError::unsupported(
                expr,
                "literal kind is not supported",
            )),
        }
    }

    fn lower_path(&mut self, path: &syn::ExprPath, expr: &Expr) -> Result<Term, LowerError> {
        if path.qself.is_some() {
            return Err(LowerError::unsupported(
                expr,
                "qualified associated paths are not supported",
            ));
        }
        let segments: Vec<String> = path
            .path
            .segments
            .iter()
            .map(|segment| segment.ident.to_string())
            .collect();
        if segments.is_empty() {
            return Err(LowerError::unsupported(expr, "empty path"));
        }

        // Substituted result or a previously computed term.
        if let Some(term) = self.bindings.get(&segments[0]) {
            if segments.len() == 1 {
                return Ok(term.clone());
            }
        }

        if let Some((_, value)) = resolve_const(self.consts, &segments) {
            return Ok(Term::int(value.to_string()));
        }

        if segments.len() == 1 {
            match segments[0].as_str() {
                "true" => return Ok(Term::boolean("true")),
                "false" => return Ok(Term::boolean("false")),
                "self" => {
                    return Err(LowerError::unsupported(
                        expr,
                        "a bare `self` is not a value; use a field such as `self.len`",
                    ))
                }
                _ => {}
            }
        }

        let symbol = self.register_var(&segments.join("_"), Sort::Int);
        Ok(Term::int(symbol))
    }

    fn lower_unary(&mut self, unary: &syn::ExprUnary, expr: &Expr) -> Result<Term, LowerError> {
        let operand = self.lower(&unary.expr)?;
        let term = match unary.op {
            UnOp::Not(_) => {
                if operand.sort != Sort::Bool {
                    return Err(LowerError::unsupported(
                        expr,
                        "`!` requires a boolean operand",
                    ));
                }
                Term::boolean(format!("(not {})", operand.text))
            }
            UnOp::Neg(_) => {
                if operand.sort != Sort::Int {
                    return Err(LowerError::unsupported(
                        expr,
                        "unary `-` requires an integer operand",
                    ));
                }
                Term::int(format!("(- {})", operand.text))
            }
            _ => {
                return Err(LowerError::unsupported(
                    expr,
                    "only `!` and unary `-` are supported",
                ))
            }
        };
        if matches!(unary.op, UnOp::Neg(_)) {
            self.record_intermediate(&term, expr);
        }
        Ok(term)
    }

    fn lower_binary(&mut self, binary: &syn::ExprBinary, expr: &Expr) -> Result<Term, LowerError> {
        // Comparisons and logical connectives produce a boolean, so their
        // operands are condition context, not part of the returned value.
        let boolean_operands = matches!(
            binary.op,
            BinOp::Eq(_)
                | BinOp::Ne(_)
                | BinOp::Lt(_)
                | BinOp::Le(_)
                | BinOp::Gt(_)
                | BinOp::Ge(_)
                | BinOp::And(_)
                | BinOp::Or(_)
        );
        let (lhs, rhs) = if boolean_operands {
            self.with_suppressed(|lowerer| {
                let lhs = lowerer.lower(&binary.left)?;
                let rhs = lowerer.lower(&binary.right)?;
                Ok::<_, LowerError>((lhs, rhs))
            })?
        } else {
            let lhs = self.lower(&binary.left)?;
            let rhs = self.lower(&binary.right)?;
            (lhs, rhs)
        };
        let (op, sort) =
            match binary.op {
                BinOp::Add(_) => ("+", Sort::Int),
                BinOp::Sub(_) => ("-", Sort::Int),
                BinOp::Mul(_) => ("*", Sort::Int),
                BinOp::Div(_) => return Err(LowerError::unsupported(
                    expr,
                    "`/` is not modelled: Rust truncates signed division toward zero, while SMT \
                     `div` is Euclidean. Use multiplication or a bound, or move the division \
                     outside the predicate",
                )),
                BinOp::Rem(_) => return Err(LowerError::unsupported(
                    expr,
                    "`%` is not modelled: Rust's remainder takes the sign of the dividend, while \
                     SMT `mod` is Euclidean. Use a bound, or move the remainder outside the \
                     predicate",
                )),
                BinOp::Eq(_) => ("=", Sort::Bool),
                BinOp::Ne(_) => ("distinct", Sort::Bool),
                BinOp::Lt(_) => ("<", Sort::Bool),
                BinOp::Le(_) => ("<=", Sort::Bool),
                BinOp::Gt(_) => (">", Sort::Bool),
                BinOp::Ge(_) => (">=", Sort::Bool),
                BinOp::And(_) => ("and", Sort::Bool),
                BinOp::Or(_) => ("or", Sort::Bool),
                BinOp::BitAnd(_)
                | BinOp::BitOr(_)
                | BinOp::BitXor(_)
                | BinOp::Shl(_)
                | BinOp::Shr(_) => {
                    return Err(LowerError::unsupported(
                        expr,
                        "bitwise and shift operators are not modelled; use arithmetic bounds",
                    ))
                }
                _ => {
                    return Err(LowerError::unsupported(
                        expr,
                        "compound assignment or unsupported operator",
                    ))
                }
            };

        if matches!(op, "and" | "or") && (lhs.sort != Sort::Bool || rhs.sort != Sort::Bool) {
            return Err(LowerError::unsupported(
                expr,
                "logical `&&` / `||` require boolean operands",
            ));
        }
        if matches!(
            op,
            "+" | "-" | "*" | "<" | "<=" | ">" | ">=" | "=" | "distinct"
        ) && (lhs.sort != Sort::Int || rhs.sort != Sort::Int)
        {
            return Err(LowerError::unsupported(
                expr,
                "arithmetic and comparisons require integer operands",
            ));
        }

        let term = Term {
            text: format!("({op} {} {})", lhs.text, rhs.text),
            sort,
        };
        if matches!(op, "+" | "-" | "*") {
            self.record_intermediate(&term, expr);
        }
        Ok(term)
    }

    fn lower_call(&mut self, call: &syn::ExprCall, expr: &Expr) -> Result<Term, LowerError> {
        let name = match call.func.as_ref() {
            Expr::Path(path) => path
                .path
                .segments
                .last()
                .map(|segment| segment.ident.to_string()),
            _ => None,
        };
        let Some(name) = name else {
            return Err(LowerError::unsupported(
                expr,
                "only direct calls to `min`, `max`, `abs`, `clamp`, `len`, `capacity` and `count` are supported",
            ));
        };
        let mut args = Vec::with_capacity(call.args.len());
        for arg in &call.args {
            args.push(self.lower(arg)?);
        }
        let term = match (name.as_str(), args.as_slice()) {
            ("min", [a, b]) => Term::int(format!(
                "(ite (<= {} {}) {} {})",
                a.text, b.text, a.text, b.text
            )),
            ("max", [a, b]) => Term::int(format!(
                "(ite (>= {} {}) {} {})",
                a.text, b.text, a.text, b.text
            )),
            ("abs", [a]) => Term::int(format!("(ite (>= {} 0) {} (- {}))", a.text, a.text, a.text)),
            ("clamp", [value, low, high]) => Term::int(format!(
                "(ite (< {} {}) {} (ite (> {} {}) {} {}))",
                value.text, low.text, low.text, value.text, high.text, high.text, value.text
            )),
            ("len", [value]) | ("capacity", [value]) | ("count", [value]) => {
                let symbol = format!("{}_{}", name, sanitize(&value.text));
                let symbol = self.register_var(&symbol, Sort::Int);
                Term::int(symbol)
            }
            _ => {
                return Err(LowerError::unsupported(
                    expr,
                    "unsupported function call or arity; supported: min/2, max/2, abs/1, clamp/3, len/1, capacity/1, count/1",
                ))
            }
        };
        if matches!(name.as_str(), "min" | "max" | "abs" | "clamp") {
            self.record_intermediate(&term, expr);
        }
        Ok(term)
    }

    fn lower_method_call(
        &mut self,
        method: &syn::ExprMethodCall,
        expr: &Expr,
    ) -> Result<Term, LowerError> {
        let name = method.method.to_string();
        if !method.args.is_empty() {
            return Err(LowerError::unsupported(
                expr,
                "method calls with arguments are not modelled",
            ));
        }
        let base = self.lower(&method.receiver)?;
        match name.as_str() {
            "len" | "capacity" | "count" => {
                let symbol =
                    self.register_var(&format!("{}_{}", name, sanitize(&base.text)), Sort::Int);
                Ok(Term::int(symbol))
            }
            _ => Err(LowerError::unsupported(
                expr,
                "only `.len()`, `.capacity()` and `.count()` method calls are supported",
            )),
        }
    }

    fn lower_field(&mut self, field: &syn::ExprField, expr: &Expr) -> Result<Term, LowerError> {
        let _ = expr;
        let member = match &field.member {
            Member::Named(name) => name.to_string(),
            Member::Unnamed(index) => format!("_{}", index.index),
        };
        let base = match field.base.as_ref() {
            Expr::Path(path) if path.path.is_ident("self") => "self".to_string(),
            Expr::Path(path) => path
                .path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect::<Vec<_>>()
                .join("_"),
            other => {
                let lowered = self.lower(other)?;
                sanitize(&lowered.text)
            }
        };
        let symbol = self.register_var(&format!("{}_{}", base, member), Sort::Int);
        Ok(Term::int(symbol))
    }

    fn register_var(&mut self, name: &str, sort: Sort) -> String {
        let symbol = sanitize(name);
        self.vars.entry(symbol.clone()).or_insert(sort);
        symbol
    }
}

fn resolve_const(consts: &ConstResolver, segments: &[String]) -> Option<(String, i128)> {
    consts.resolve_primitive(segments)
}

/// Make a valid SMT-LIB symbol out of an arbitrary Rust-ish name.
pub fn sanitize(name: &str) -> String {
    let name = name.trim_start_matches("r#");
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        out.push('v');
    }
    if out.as_bytes()[0].is_ascii_digit() {
        out.insert(0, 'v');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use syn::parse_quote;

    fn lower(expr: Expr) -> Term {
        let consts = ConstResolver::builtin();
        Lowerer::new(&consts).lower(&expr).unwrap()
    }

    #[test]
    fn lowers_arithmetic_and_comparison() {
        let term = lower(parse_quote!(len + 1 <= MAX_DIM * 2));
        assert_eq!(term.text, "(<= (+ len 1) (* MAX_DIM 2))");
        assert_eq!(term.sort, Sort::Bool);
    }

    #[test]
    fn lowers_booleans() {
        let term = lower(parse_quote!(len > 0 && index < capacity));
        assert_eq!(term.text, "(and (> len 0) (< index capacity))");
    }

    #[test]
    fn lowers_constants() {
        let mut consts = ConstResolver::builtin();
        consts.insert("MAX_DIM", 1024);
        let term = Lowerer::new(&consts)
            .lower(&parse_quote!(len <= MAX_DIM))
            .unwrap();
        assert_eq!(term.text, "(<= len 1024)");
    }

    #[test]
    fn lowers_primitive_limits() {
        let term = lower(parse_quote!(len < usize::MAX));
        assert_eq!(term.text, "(< len 18446744073709551615)");
    }

    #[test]
    fn lowers_ite() {
        let term = lower(parse_quote!(if len > 0 { 1 } else { 2 }));
        assert_eq!(term.text, "(ite (> len 0) 1 2)");
    }

    #[test]
    fn lowers_methods_and_fields() {
        let term = lower(parse_quote!(v.len() <= self.capacity));
        assert_eq!(term.text, "(<= len_v self_capacity)");
    }

    #[test]
    fn rejects_arrays() {
        let consts = ConstResolver::builtin();
        let err = Lowerer::new(&consts)
            .lower(&parse_quote!(items[0]))
            .unwrap_err();
        assert!(err.message.contains("indexing"));
    }

    #[test]
    fn rejects_casts_instead_of_ignoring_them() {
        let consts = ConstResolver::builtin();
        let err = Lowerer::new(&consts)
            .lower(&parse_quote!((x as i32) as i64))
            .unwrap_err();
        assert!(err.message.contains("`as` casts are not modelled"));
    }

    #[test]
    fn rejects_division() {
        let consts = ConstResolver::builtin();
        let err = Lowerer::new(&consts)
            .lower(&parse_quote!(x / 2))
            .unwrap_err();
        assert!(err.message.contains("`/` is not modelled"));
    }

    #[test]
    fn rejects_remainder() {
        let consts = ConstResolver::builtin();
        let err = Lowerer::new(&consts)
            .lower(&parse_quote!(x % 2))
            .unwrap_err();
        assert!(err.message.contains("`%` is not modelled"));
    }
}
