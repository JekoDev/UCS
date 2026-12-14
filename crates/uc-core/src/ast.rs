use crate::diagnostic::Span;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ArrayElementType { Int, Float, Bool, String, Model(std::sync::Arc<str>) }

impl ArrayElementType {
    pub fn from_type(ty: Type) -> Option<Self> {
        match ty {
            Type::Int => Some(Self::Int),
            Type::Float => Some(Self::Float),
            Type::Bool => Some(Self::Bool),
            Type::String => Some(Self::String),
            Type::Model(name) => Some(Self::Model(name)),
            _ => None,
        }
    }

    pub fn ty(self) -> Type {
        match self {
            Self::Int => Type::Int,
            Self::Float => Type::Float,
            Self::Bool => Type::Bool,
            Self::String => Type::String,
            Self::Model(name) => Type::Model(name),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type { Int, Float, Bool, String, Array(ArrayElementType), Model(std::sync::Arc<str>), Unit, Error }

impl Type {
    pub fn model_dependency(&self) -> Option<&str> {
        match self {
            Self::Model(name) | Self::Array(ArrayElementType::Model(name)) => Some(name),
            _ => None,
        }
    }

    pub fn name(&self) -> String {
        match self {
            Self::Model(name) => name.as_ref(),
            Self::Int => "Int",
            Self::Float => "Float",
            Self::Bool => "Bool",
            Self::String => "String",
            Self::Array(element) => return format!("Array<{}>", element.clone().ty().name()),
            Self::Unit => "Unit",
            Self::Error => "<error>",
        }.to_owned()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub models: Vec<Model>,
    pub functions: Vec<Function>,
    pub imports: Vec<Import>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub name: String,
    pub fields: Vec<Parameter>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    /// Project-relative path to another `.uc` file.
    pub path: String,
    /// Project-relative path of the source file that declares this import.
    pub source_path: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Function {
    pub api_path: Option<String>,
    pub api_post: bool,
    pub is_test: bool,
    pub name_span: Span,
    pub name: String,
    pub source_path: Option<String>,
    pub exported: bool,
    pub file_path: Option<String>,
    pub file_path_span: Option<Span>,
    pub folder_path: Option<String>,
    pub folder_path_span: Option<Span>,
    pub target: Option<String>,
    pub target_span: Option<Span>,
    pub parameters: Vec<Parameter>,
    pub return_type: Option<Type>,
    pub body: Vec<Statement>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameter { pub name: String, pub ty: Type, pub span: Span }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statement { pub kind: StatementKind, pub span: Span }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StatementKind {
    Let { name: String, name_span: Span, annotation: Option<Type>, mutable: bool, initializer: Expression },
    Assignment { name: String, value: Expression },
    Return(Option<Expression>),
    Break,
    Continue,
    If { condition: Expression, then_branch: Vec<Statement>, else_branch: Option<Vec<Statement>> },
    While { condition: Expression, body: Vec<Statement> },
    For { name: String, name_span: Span, iterable: Expression, body: Vec<Statement> },
    Call(Expression),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expression { pub kind: ExpressionKind, pub span: Span }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExpressionKind {
    Integer(String),
    Float(String),
    String(String),
    Bool(bool),
    Name(String),
    Field { object: Box<Expression>, name: String, name_span: Span },
    Array(Vec<Expression>),
    Index { array: Box<Expression>, index: Box<Expression> },
    Call { name: String, arguments: Vec<Expression> },
    Group(Box<Expression>),
    Unary { op: UnaryOperator, operand: Box<Expression> },
    Binary { left: Box<Expression>, op: BinaryOperator, right: Box<Expression> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOperator { Negate, Not }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOperator {
    Add, Subtract, Multiply, Divide, Remainder,
    Less, LessEqual, Greater, GreaterEqual,
    Equal, NotEqual, And, Or,
}

impl BinaryOperator {
    pub fn is_comparison(self) -> bool {
        matches!(self, Self::Less | Self::LessEqual | Self::Greater | Self::GreaterEqual | Self::Equal | Self::NotEqual)
    }
}
