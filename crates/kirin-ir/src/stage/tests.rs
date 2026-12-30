use std::convert::Infallible;

use super::*;
use crate::{
    Block, BranchStatement, CFG, CompileStage, DiGraph, Dialect, GlobalSymbol, HasArgumentFields,
    HasArguments, HasArgumentsMut, HasBlocks, HasBlocksMut, HasCFG, HasCFGMut, HasDigraphs,
    HasDigraphsMut, HasResultFields, HasResults, HasResultsMut, HasStageInfo, HasSuccessors,
    HasSuccessorsMut, HasSymbols, HasSymbolsMut, HasUngraphs, HasUngraphsMut, Id, IsConstant,
    IsEdge, IsPure, IsSpeculatable, IsTerminator, Program, ResultValue, SSAValue, StageInfo,
    StageMeta, StagedNamePolicy, Successor, Symbol, UnGraph, ValueField,
};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub(crate) enum TestType {
    #[default]
    Any,
}

impl std::fmt::Display for TestType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TestType::Any => write!(f, "Any"),
        }
    }
}

macro_rules! impl_empty_dialect_traits {
    ($dialect:ty) => {
        impl<'a> HasArguments<'a> for $dialect {
            type Iter = std::iter::Empty<&'a SSAValue>;

            fn arguments(&'a self) -> Self::Iter {
                std::iter::empty()
            }
        }

        impl<'a> HasArgumentsMut<'a> for $dialect {
            type IterMut = std::iter::Empty<&'a mut SSAValue>;

            fn arguments_mut(&'a mut self) -> Self::IterMut {
                std::iter::empty()
            }
        }

        impl<'a> HasArgumentFields<'a> for $dialect {
            type Iter = std::iter::Empty<ValueField<'a, SSAValue>>;

            fn argument_fields(&'a self) -> Self::Iter {
                std::iter::empty()
            }
        }

        impl<'a> HasResultFields<'a> for $dialect {
            type Iter = std::iter::Empty<ValueField<'a, ResultValue>>;

            fn result_fields(&'a self) -> Self::Iter {
                std::iter::empty()
            }
        }

        impl<'a> HasResults<'a> for $dialect {
            type Iter = std::iter::Empty<&'a ResultValue>;

            fn results(&'a self) -> Self::Iter {
                std::iter::empty()
            }
        }

        impl<'a> HasResultsMut<'a> for $dialect {
            type IterMut = std::iter::Empty<&'a mut ResultValue>;

            fn results_mut(&'a mut self) -> Self::IterMut {
                std::iter::empty()
            }
        }

        impl<'a> HasSymbols<'a> for $dialect {
            type Iter = std::iter::Empty<&'a Symbol>;

            fn symbols(&'a self) -> Self::Iter {
                std::iter::empty()
            }
        }

        impl<'a> HasSymbolsMut<'a> for $dialect {
            type IterMut = std::iter::Empty<&'a mut Symbol>;

            fn symbols_mut(&'a mut self) -> Self::IterMut {
                std::iter::empty()
            }
        }

        impl<'a> HasBlocks<'a> for $dialect {
            type Iter = std::iter::Empty<&'a Block>;

            fn blocks(&'a self) -> Self::Iter {
                std::iter::empty()
            }
        }

        impl<'a> HasBlocksMut<'a> for $dialect {
            type IterMut = std::iter::Empty<&'a mut Block>;

            fn blocks_mut(&'a mut self) -> Self::IterMut {
                std::iter::empty()
            }
        }

        impl<'a> HasSuccessors<'a> for $dialect {
            type Iter = std::iter::Empty<&'a Successor>;

            fn successors(&'a self) -> Self::Iter {
                std::iter::empty()
            }
        }

        impl<'a> HasSuccessorsMut<'a> for $dialect {
            type IterMut = std::iter::Empty<&'a mut Successor>;

            fn successors_mut(&'a mut self) -> Self::IterMut {
                std::iter::empty()
            }
        }

        impl<'a> HasCFG<'a> for $dialect {
            type Iter = std::iter::Empty<&'a CFG>;

            fn cfgs(&'a self) -> Self::Iter {
                std::iter::empty()
            }
        }

        impl<'a> HasCFGMut<'a> for $dialect {
            type IterMut = std::iter::Empty<&'a mut CFG>;

            fn cfgs_mut(&'a mut self) -> Self::IterMut {
                std::iter::empty()
            }
        }

        impl IsTerminator for $dialect {
            fn is_terminator(&self) -> bool {
                false
            }
        }

        impl IsConstant for $dialect {
            fn is_constant(&self) -> bool {
                false
            }
        }

        impl IsPure for $dialect {
            fn is_pure(&self) -> bool {
                true
            }
        }

        impl IsSpeculatable for $dialect {
            fn is_speculatable(&self) -> bool {
                true
            }
        }

        impl<'a> HasDigraphs<'a> for $dialect {
            type Iter = std::iter::Empty<&'a DiGraph>;
            fn digraphs(&'a self) -> Self::Iter {
                std::iter::empty()
            }
        }

        impl<'a> HasDigraphsMut<'a> for $dialect {
            type IterMut = std::iter::Empty<&'a mut DiGraph>;
            fn digraphs_mut(&'a mut self) -> Self::IterMut {
                std::iter::empty()
            }
        }

        impl<'a> HasUngraphs<'a> for $dialect {
            type Iter = std::iter::Empty<&'a UnGraph>;
            fn ungraphs(&'a self) -> Self::Iter {
                std::iter::empty()
            }
        }

        impl<'a> HasUngraphsMut<'a> for $dialect {
            type IterMut = std::iter::Empty<&'a mut UnGraph>;
            fn ungraphs_mut(&'a mut self) -> Self::IterMut {
                std::iter::empty()
            }
        }

        impl IsEdge for $dialect {
            fn is_edge(&self) -> bool {
                false
            }
        }

        impl BranchStatement for $dialect {
            fn successor_operands(&self, _index: usize) -> Option<&[SSAValue]> {
                None
            }
            fn successor_operands_mut(&mut self, _index: usize) -> Option<&mut Vec<SSAValue>> {
                None
            }
        }

        impl crate::YieldsIntoResults for $dialect {
            fn without_results(&self, _dropped: &[usize]) -> Option<Self> {
                None
            }
            fn without_yielded(&self, _dropped: &[usize]) -> Option<Self> {
                None
            }
            fn results_from_yields(&self) -> Option<crate::ResultsFromYields> {
                None
            }
        }
    };
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LangA;
impl_empty_dialect_traits!(LangA);
impl Dialect for LangA {
    type Type = TestType;
    type Signatures = crate::ShapeSemantics;
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LangB;
impl_empty_dialect_traits!(LangB);
impl Dialect for LangB {
    type Type = TestType;
    type Signatures = crate::ShapeSemantics;
}

#[derive(Debug)]
enum TestStage {
    A(StageInfo<LangA>),
    B(StageInfo<LangB>),
}

#[derive(Debug)]
enum AOnlyStage {
    A(StageInfo<LangA>),
    B(StageInfo<LangB>),
}

impl HasStageInfo<LangA> for TestStage {
    fn try_stage_info(&self) -> Option<&StageInfo<LangA>> {
        match self {
            TestStage::A(stage) => Some(stage),
            TestStage::B(_) => None,
        }
    }

    fn try_stage_info_mut(&mut self) -> Option<&mut StageInfo<LangA>> {
        match self {
            TestStage::A(stage) => Some(stage),
            TestStage::B(_) => None,
        }
    }
}

impl HasStageInfo<LangA> for AOnlyStage {
    fn try_stage_info(&self) -> Option<&StageInfo<LangA>> {
        match self {
            AOnlyStage::A(stage) => Some(stage),
            AOnlyStage::B(_) => None,
        }
    }

    fn try_stage_info_mut(&mut self) -> Option<&mut StageInfo<LangA>> {
        match self {
            AOnlyStage::A(stage) => Some(stage),
            AOnlyStage::B(_) => None,
        }
    }
}

impl HasStageInfo<LangB> for TestStage {
    fn try_stage_info(&self) -> Option<&StageInfo<LangB>> {
        match self {
            TestStage::A(_) => None,
            TestStage::B(stage) => Some(stage),
        }
    }

    fn try_stage_info_mut(&mut self) -> Option<&mut StageInfo<LangB>> {
        match self {
            TestStage::A(_) => None,
            TestStage::B(stage) => Some(stage),
        }
    }
}

impl HasStageInfo<LangB> for AOnlyStage {
    fn try_stage_info(&self) -> Option<&StageInfo<LangB>> {
        match self {
            AOnlyStage::A(_) => None,
            AOnlyStage::B(stage) => Some(stage),
        }
    }

    fn try_stage_info_mut(&mut self) -> Option<&mut StageInfo<LangB>> {
        match self {
            AOnlyStage::A(_) => None,
            AOnlyStage::B(stage) => Some(stage),
        }
    }
}

impl StageMeta for TestStage {
    type Languages = (LangA, (LangB, ()));

    fn stage_name(&self) -> Option<GlobalSymbol> {
        match self {
            TestStage::A(stage) => stage.name(),
            TestStage::B(stage) => stage.name(),
        }
    }

    fn set_stage_name(&mut self, name: Option<GlobalSymbol>) {
        match self {
            TestStage::A(stage) => stage.set_name(name),
            TestStage::B(stage) => stage.set_name(name),
        }
    }

    fn stage_id(&self) -> Option<CompileStage> {
        match self {
            TestStage::A(stage) => stage.stage_id(),
            TestStage::B(stage) => stage.stage_id(),
        }
    }

    fn set_stage_id(&mut self, id: Option<CompileStage>) {
        match self {
            TestStage::A(stage) => stage.set_stage_id(id),
            TestStage::B(stage) => stage.set_stage_id(id),
        }
    }

    fn from_stage_name(stage_name: &str) -> Result<Self, String> {
        match stage_name {
            "a" => Ok(TestStage::A(StageInfo::<LangA>::default())),
            "b" => Ok(TestStage::B(StageInfo::<LangB>::default())),
            _ => Err(format!("unknown stage '{stage_name}'")),
        }
    }

    fn declared_stage_names() -> &'static [&'static str] {
        &["a", "b"]
    }
}

impl StageMeta for AOnlyStage {
    type Languages = (LangA, ());

    fn stage_name(&self) -> Option<GlobalSymbol> {
        match self {
            AOnlyStage::A(stage) => stage.name(),
            AOnlyStage::B(stage) => stage.name(),
        }
    }

    fn set_stage_name(&mut self, name: Option<GlobalSymbol>) {
        match self {
            AOnlyStage::A(stage) => stage.set_name(name),
            AOnlyStage::B(stage) => stage.set_name(name),
        }
    }

    fn stage_id(&self) -> Option<CompileStage> {
        match self {
            AOnlyStage::A(stage) => stage.stage_id(),
            AOnlyStage::B(stage) => stage.stage_id(),
        }
    }

    fn set_stage_id(&mut self, id: Option<CompileStage>) {
        match self {
            AOnlyStage::A(stage) => stage.set_stage_id(id),
            AOnlyStage::B(stage) => stage.set_stage_id(id),
        }
    }

    fn from_stage_name(stage_name: &str) -> Result<Self, String> {
        match stage_name {
            "a" => Ok(AOnlyStage::A(StageInfo::<LangA>::default())),
            "b" => Ok(AOnlyStage::B(StageInfo::<LangB>::default())),
            _ => Err(format!("unknown stage '{stage_name}'")),
        }
    }

    fn declared_stage_names() -> &'static [&'static str] {
        &["a", "b"]
    }
}

struct IdentifyStage;

impl StageAction<TestStage, LangA> for IdentifyStage {
    type Output = &'static str;
    type Error = Infallible;

    fn run(
        &mut self,
        stage_id: CompileStage,
        stage: &StageInfo<LangA>,
    ) -> Result<Self::Output, Self::Error> {
        assert_eq!(stage.stage_id(), Some(stage_id));
        Ok("A")
    }
}

impl StageAction<TestStage, LangB> for IdentifyStage {
    type Output = &'static str;
    type Error = Infallible;

    fn run(
        &mut self,
        stage_id: CompileStage,
        stage: &StageInfo<LangB>,
    ) -> Result<Self::Output, Self::Error> {
        assert_eq!(stage.stage_id(), Some(stage_id));
        Ok("B")
    }
}

struct SetPolicy;

impl StageActionMut<TestStage, LangA> for SetPolicy {
    type Output = &'static str;
    type Error = Infallible;

    fn run(
        &mut self,
        stage_id: CompileStage,
        stage: &mut StageInfo<LangA>,
    ) -> Result<Self::Output, Self::Error> {
        assert_eq!(stage.stage_id(), Some(stage_id));
        stage.set_staged_name_policy(StagedNamePolicy::MultipleDispatch);
        Ok("A")
    }
}

impl StageActionMut<TestStage, LangB> for SetPolicy {
    type Output = &'static str;
    type Error = Infallible;

    fn run(
        &mut self,
        stage_id: CompileStage,
        stage: &mut StageInfo<LangB>,
    ) -> Result<Self::Output, Self::Error> {
        assert_eq!(stage.stage_id(), Some(stage_id));
        stage.set_staged_name_policy(StagedNamePolicy::MultipleDispatch);
        Ok("B")
    }
}

struct IdentifyAOnly;

impl StageAction<AOnlyStage, LangA> for IdentifyAOnly {
    type Output = &'static str;
    type Error = StageDispatchMiss;

    fn run(
        &mut self,
        stage_id: CompileStage,
        stage: &StageInfo<LangA>,
    ) -> Result<Self::Output, Self::Error> {
        assert_eq!(stage.stage_id(), Some(stage_id));
        Ok("A")
    }
}

struct SetPolicyAOnly;

impl StageActionMut<AOnlyStage, LangA> for SetPolicyAOnly {
    type Output = &'static str;
    type Error = StageDispatchMiss;

    fn run(
        &mut self,
        stage_id: CompileStage,
        stage: &mut StageInfo<LangA>,
    ) -> Result<Self::Output, Self::Error> {
        assert_eq!(stage.stage_id(), Some(stage_id));
        stage.set_staged_name_policy(StagedNamePolicy::MultipleDispatch);
        Ok("A")
    }
}

#[test]
fn dispatch_stage_runs_matching_language_action() {
    let mut program: Program<TestStage> = Program::new();
    let a = program
        .add_stage()
        .stage(TestStage::A(StageInfo::default()))
        .name("a")
        .new();
    let b = program
        .add_stage()
        .stage(TestStage::B(StageInfo::default()))
        .name("b")
        .new();

    let mut action = IdentifyStage;
    assert_eq!(program.dispatch_stage(a, &mut action).unwrap(), Some("A"));
    assert_eq!(program.dispatch_stage(b, &mut action).unwrap(), Some("B"));

    let missing = CompileStage::new(Id::from_raw(999));
    assert_eq!(program.dispatch_stage(missing, &mut action).unwrap(), None);
}

#[test]
fn dispatch_stage_mut_runs_matching_language_action() {
    let mut program: Program<TestStage> = Program::new();
    let a = program
        .add_stage()
        .stage(TestStage::A(StageInfo::default()))
        .name("a")
        .new();
    let b = program
        .add_stage()
        .stage(TestStage::B(StageInfo::default()))
        .name("b")
        .new();

    let mut action = SetPolicy;
    assert_eq!(
        program.dispatch_stage_mut(a, &mut action).unwrap(),
        Some("A")
    );
    assert_eq!(
        program.dispatch_stage_mut(b, &mut action).unwrap(),
        Some("B")
    );

    let a_policy = match program.stage(a).unwrap() {
        TestStage::A(stage) => stage.staged_name_policy(),
        TestStage::B(_) => panic!("expected stage A"),
    };
    let b_policy = match program.stage(b).unwrap() {
        TestStage::A(_) => panic!("expected stage B"),
        TestStage::B(stage) => stage.staged_name_policy(),
    };

    assert_eq!(a_policy, StagedNamePolicy::MultipleDispatch);
    assert_eq!(b_policy, StagedNamePolicy::MultipleDispatch);

    let missing = CompileStage::new(Id::from_raw(999));
    assert_eq!(
        program.dispatch_stage_mut(missing, &mut action).unwrap(),
        None
    );
}

#[test]
fn dispatch_stage_or_else_reports_miss_kind() {
    let mut program: Program<AOnlyStage> = Program::new();
    let a = program
        .add_stage()
        .stage(AOnlyStage::A(StageInfo::default()))
        .name("a")
        .new();
    let b = program
        .add_stage()
        .stage(AOnlyStage::B(StageInfo::default()))
        .name("b")
        .new();

    let mut action = IdentifyAOnly;
    assert_eq!(
        program.dispatch_stage_or_else(a, &mut action, |miss| miss),
        Ok("A")
    );
    assert_eq!(
        program.dispatch_stage_or_else(b, &mut action, |miss| miss),
        Err(StageDispatchMiss::MissingDialect)
    );

    let missing = CompileStage::new(Id::from_raw(999));
    assert_eq!(
        program.dispatch_stage_or_else(missing, &mut action, |miss| miss),
        Err(StageDispatchMiss::MissingStage)
    );
}

#[test]
fn dispatch_stage_mut_or_else_reports_miss_kind() {
    let mut program: Program<AOnlyStage> = Program::new();
    let a = program
        .add_stage()
        .stage(AOnlyStage::A(StageInfo::default()))
        .name("a")
        .new();
    let b = program
        .add_stage()
        .stage(AOnlyStage::B(StageInfo::default()))
        .name("b")
        .new();

    let mut action = SetPolicyAOnly;
    assert_eq!(
        program.dispatch_stage_mut_or_else(a, &mut action, |miss| miss),
        Ok("A")
    );
    assert_eq!(
        program.dispatch_stage_mut_or_else(b, &mut action, |miss| miss),
        Err(StageDispatchMiss::MissingDialect)
    );

    let missing = CompileStage::new(Id::from_raw(999));
    assert_eq!(
        program.dispatch_stage_mut_or_else(missing, &mut action, |miss| miss),
        Err(StageDispatchMiss::MissingStage)
    );
}

#[test]
fn dispatch_stage_required_reports_miss_kind() {
    let mut program: Program<AOnlyStage> = Program::new();
    let a = program
        .add_stage()
        .stage(AOnlyStage::A(StageInfo::default()))
        .name("a")
        .new();
    let b = program
        .add_stage()
        .stage(AOnlyStage::B(StageInfo::default()))
        .name("b")
        .new();

    let mut action = IdentifyAOnly;
    assert_eq!(program.dispatch_stage_required(a, &mut action), Ok("A"));
    assert!(matches!(
        program.dispatch_stage_required(b, &mut action),
        Err(StageDispatchRequiredError::Miss(
            StageDispatchMiss::MissingDialect
        ))
    ));

    let missing = CompileStage::new(Id::from_raw(999));
    assert!(matches!(
        program.dispatch_stage_required(missing, &mut action),
        Err(StageDispatchRequiredError::Miss(
            StageDispatchMiss::MissingStage
        ))
    ));
}

#[test]
fn dispatch_stage_mut_required_reports_miss_kind() {
    let mut program: Program<AOnlyStage> = Program::new();
    let a = program
        .add_stage()
        .stage(AOnlyStage::A(StageInfo::default()))
        .name("a")
        .new();
    let b = program
        .add_stage()
        .stage(AOnlyStage::B(StageInfo::default()))
        .name("b")
        .new();

    let mut action = SetPolicyAOnly;
    assert_eq!(program.dispatch_stage_mut_required(a, &mut action), Ok("A"));
    assert!(matches!(
        program.dispatch_stage_mut_required(b, &mut action),
        Err(StageDispatchRequiredError::Miss(
            StageDispatchMiss::MissingDialect
        ))
    ));

    let missing = CompileStage::new(Id::from_raw(999));
    assert!(matches!(
        program.dispatch_stage_mut_required(missing, &mut action),
        Err(StageDispatchRequiredError::Miss(
            StageDispatchMiss::MissingStage
        ))
    ));
}

/// `Quarantined::from_stage` renders from the stage info inside the stage, not
/// from the stage itself — a program slot holds the whole stage enum, so that
/// is what must be taken custody of, but only a `StageInfo` can be dumped.
#[test]
fn from_stage_renders_the_stage_info_inside_the_stage() {
    let stage = TestStage::A(StageInfo::<LangA>::default());

    let quarantined = crate::Quarantined::from_stage::<LangA>(
        stage,
        crate::QuarantineCause::Panic("boom".to_string()),
        Vec::new(),
    );

    assert!(
        quarantined.report().contains("== statements"),
        "expected an arena dump, got:\n{}",
        quarantined.report()
    );
}

/// A stage that holds no stage info for the dialect asked for still produces an
/// artifact. Unreachable through the pass wrapper, which only quarantines a
/// stage whose stage info it just rewrote, but the constructor must not unwind
/// on a path that is already handling a failure.
#[test]
fn from_stage_falls_back_when_the_dialect_does_not_match() {
    // `TestStage::B` holds `LangB` stage info, so `HasStageInfo<LangA>` misses.
    let stage = TestStage::B(StageInfo::<LangB>::default());

    let quarantined = crate::Quarantined::from_stage::<LangA>(
        stage,
        crate::QuarantineCause::Panic("boom".to_string()),
        Vec::new(),
    );

    assert!(
        quarantined.report().contains("== no stage info =="),
        "expected the stage-info-less fallback, got:\n{}",
        quarantined.report()
    );
    assert!(matches!(
        quarantined.cause(),
        crate::QuarantineCause::Panic(_)
    ));
}

// ---------------------------------------------------------------------------
// `Program::run_pass`
//
// The wrapper's own job is the slot state machine around the pass: which
// outcomes leave the program untouched, and which one kills a position. The
// pass mechanics it delegates to are covered by `tests/pass.rs`.
// ---------------------------------------------------------------------------

use crate::{RewriteError, StagePassError};

/// A program whose only position holds a `LangA` stage.
fn lang_a_program() -> (Program<TestStage>, CompileStage) {
    let mut program: Program<TestStage> = Program::new();
    let id = program
        .add_stage()
        .stage(TestStage::A(StageInfo::default()))
        .name("source")
        .new();
    (program, id)
}

#[test]
fn run_pass_returns_the_pass_value_and_leaves_the_stage_usable() {
    let (mut program, id) = lang_a_program();

    let output = program
        .run_pass::<LangA, _, _, RewriteError>(id, |_rewriter| Ok(7))
        .expect("a pass that succeeds hands its stage back");

    assert_eq!(output, 7);
    assert!(
        program.stage(id).is_some(),
        "the stage returned to its slot"
    );
    assert!(program.quarantined(id).is_none());
}

#[test]
fn run_pass_poisons_the_position_when_the_pass_fails() {
    let (mut program, id) = lang_a_program();

    let error = program
        .run_pass::<LangA, _, (), _>(id, |_rewriter| Err(RewriteError::UnexpectedTerminator))
        .expect_err("a failing pass must not hand back a usable stage");

    assert_eq!(error, StagePassError::PassFailed);
    assert!(
        program.stage(id).is_none(),
        "a poisoned position must not lend its stage out again"
    );
    assert!(
        program.quarantined(id).is_some(),
        "the failure artifact stays readable at that position"
    );
}

#[test]
fn a_poisoned_position_keeps_its_name_and_id() {
    let (mut program, id) = lang_a_program();
    let _ = program.run_pass::<LangA, _, (), _>(id, |_| Err(RewriteError::UnexpectedTerminator));

    // `CompileStage` is a raw index, so poisoning must not renumber anything.
    assert_eq!(program.stage_by_name("source"), Some(id));
}

/// A `lang_a_program` whose stage was renamed from `source` to `lowered`.
fn renamed_lang_a_program() -> (Program<TestStage>, CompileStage) {
    let (mut program, id) = lang_a_program();
    let renamed = program.intern("lowered");
    program
        .stage_mut(id)
        .expect("the stage is present")
        .set_stage_name(Some(renamed));
    (program, id)
}

#[test]
fn renaming_a_present_stage_renames_its_position() {
    let (program, id) = renamed_lang_a_program();

    // The printer reads the stage's own name, so lookup must follow it rather
    // than a copy taken when the stage was added.
    assert_eq!(program.stage_by_name("lowered"), Some(id));
    assert_eq!(program.stage_by_name("source"), None);
    assert_eq!(
        program.stage_names().collect::<Vec<_>>(),
        vec![(id, program.lookup_symbol("lowered"))]
    );
}

#[test]
fn a_transferred_position_answers_to_the_name_its_stage_left_with() {
    let (mut program, id) = renamed_lang_a_program();

    // Only an unwind outside `run_pass`'s catch strands a slot like this.
    let _lost = program
        .slot_mut(id)
        .and_then(StageSlot::take)
        .expect("the stage is present");

    assert_eq!(program.stage_status(id), Some(StageStatus::Transferred));
    assert_eq!(program.stage_by_name("lowered"), Some(id));
    assert_eq!(program.stage_by_name("source"), None);
}

#[test]
fn a_poisoned_position_answers_to_the_name_its_stage_left_with() {
    let (mut program, id) = renamed_lang_a_program();
    let _ = program.run_pass::<LangA, _, (), _>(id, |_| Err(RewriteError::UnexpectedTerminator));

    assert_eq!(program.stage_status(id), Some(StageStatus::Poisoned));
    assert_eq!(program.stage_by_name("lowered"), Some(id));
    assert_eq!(program.stage_by_name("source"), None);
}

#[test]
fn run_pass_restores_the_stage_when_the_dialect_does_not_match() {
    let (mut program, id) = lang_a_program();

    // The position holds a `LangA` stage, so a `LangB` pass cannot run on it.
    let error = program
        .run_pass::<LangB, _, (), RewriteError>(id, |_rewriter| Ok(()))
        .expect_err("a pass for the wrong dialect cannot run");

    assert_eq!(error, StagePassError::DialectMismatch);
    assert!(
        program.stage(id).is_some(),
        "nothing ran, so the stage must go back rather than strand the slot"
    );
    assert!(program.quarantined(id).is_none());
}

#[test]
fn run_pass_refuses_an_unknown_position() {
    let (mut program, _) = lang_a_program();
    let missing = CompileStage::new(Id::from_raw(999));

    let error = program
        .run_pass::<LangA, _, (), RewriteError>(missing, |_| Ok(()))
        .expect_err("there is no such position");

    assert_eq!(error, StagePassError::UnknownStage);
}

#[test]
fn run_pass_refuses_a_position_an_earlier_pass_poisoned() {
    let (mut program, id) = lang_a_program();
    let _ = program.run_pass::<LangA, _, (), _>(id, |_| Err(RewriteError::UnexpectedTerminator));

    let error = program
        .run_pass::<LangA, _, (), RewriteError>(id, |_| Ok(()))
        .expect_err("a dead stage is refused, not rewritten again");

    assert_eq!(error, StagePassError::StagePoisoned);
}

#[test]
fn poisoning_one_position_leaves_the_others_usable() {
    let mut program: Program<TestStage> = Program::new();
    let first = program
        .add_stage()
        .stage(TestStage::A(StageInfo::default()))
        .name("first")
        .new();
    let second = program
        .add_stage()
        .stage(TestStage::A(StageInfo::default()))
        .name("second")
        .new();

    let _ = program.run_pass::<LangA, _, (), _>(first, |_| Err(RewriteError::UnexpectedTerminator));

    assert!(program.stage(first).is_none(), "only `first` is dead");
    assert!(program.stage(second).is_some());
    assert_eq!(
        program.run_pass::<LangA, _, _, RewriteError>(second, |_| Ok(1)),
        Ok(1)
    );
}

#[test]
fn stage_status_names_all_three_states() {
    let (mut program, id) = lang_a_program();
    assert_eq!(program.stage_status(id), Some(StageStatus::Present));

    let _ = program.run_pass::<LangA, _, (), _>(id, |_| Err(RewriteError::UnexpectedTerminator));
    assert_eq!(program.stage_status(id), Some(StageStatus::Poisoned));

    let missing = CompileStage::new(Id::from_raw(999));
    assert_eq!(program.stage_status(missing), None);
}

#[test]
fn dispatch_distinguishes_a_poisoned_position_from_a_missing_one() {
    let mut program: Program<AOnlyStage> = Program::new();
    let a = program
        .add_stage()
        .stage(AOnlyStage::A(StageInfo::default()))
        .name("a")
        .new();

    let _ = program.run_pass::<LangA, _, (), _>(a, |_| Err(RewriteError::UnexpectedTerminator));

    // The position is real and still named; only its stage is gone. Reporting
    // `MissingStage` would send someone looking for a bad stage id instead of
    // the pass that killed this one.
    let mut action = IdentifyAOnly;
    assert_eq!(
        program.dispatch_stage_or_else(a, &mut action, |miss| miss),
        Err(StageDispatchMiss::StageUnavailable)
    );
    assert_eq!(
        program.dispatch_stage_required(a, &mut action),
        Err(StageDispatchRequiredError::Miss(
            StageDispatchMiss::StageUnavailable
        ))
    );

    let missing = CompileStage::new(Id::from_raw(999));
    assert_eq!(
        program.dispatch_stage_or_else(missing, &mut action, |miss| miss),
        Err(StageDispatchMiss::MissingStage)
    );
}

#[test]
fn stage_names_lists_every_position_including_poisoned_ones() {
    let mut program: Program<TestStage> = Program::new();
    let first = program
        .add_stage()
        .stage(TestStage::A(StageInfo::default()))
        .name("first")
        .new();
    let second = program
        .add_stage()
        .stage(TestStage::A(StageInfo::default()))
        .name("second")
        .new();

    let _ = program.run_pass::<LangA, _, (), _>(first, |_| Err(RewriteError::UnexpectedTerminator));

    // `stages()` skips the poisoned position; `stage_names()` must not, or
    // every id derived from its iteration order is off by one.
    assert_eq!(program.stages().count(), 1);
    let listed: Vec<CompileStage> = program.stage_names().map(|(id, _)| id).collect();
    assert_eq!(listed, vec![first, second]);
}

// ---------------------------------------------------------------------------
// `StageInfo::with_builder` checks what the session created
// ---------------------------------------------------------------------------

mod session_check {
    use crate::arena::GetInfo;
    use crate::testing::dialect::{TestLang, TestType, new_stage};
    use crate::{BuilderSSAKind, FinalizeError, SSAValue, StageInfo};

    /// A finalized stage with one block reading its argument.
    fn stage_with_a_value() -> (StageInfo<TestLang>, SSAValue) {
        let mut stage = new_stage();
        let x = stage.block_argument().index(0);
        let reader = stage.statement().definition(TestLang::Use(x)).new();
        let block = stage.block().argument(TestType::I32).stmt(reader).new();
        let stage = stage.finalize().expect("valid IR");
        let x = SSAValue::from(stage.nodes.blocks[block].arguments[0]);
        (stage, x)
    }

    #[test]
    fn an_untyped_value_is_reported_by_name() {
        let (mut stage, x) = stage_with_a_value();
        let mut untyped = None;
        let err = stage
            .with_builder(|b| {
                let reader = b.statement().definition(TestLang::Use(x)).new();
                untyped = Some(
                    b.untyped_ssa()
                        .kind(BuilderSSAKind::Result(reader, 0))
                        .new(),
                );
            })
            .expect_err("a value without a type cannot be finalized");
        let untyped = untyped.expect("the session ran");
        assert_eq!(err, FinalizeError::MissingType(untyped));
        // The session is undone: what it built is gone.
        assert_eq!(stage.statement_arena().len(), 1);
        assert_eq!(stage.ssa_arena().len(), crate::Id::from(untyped).raw());
        assert!(x.get_info(&stage).is_some());
        // Later sessions work as usual.
        stage
            .with_builder(|b| {
                b.statement().definition(TestLang::Use(x)).new();
            })
            .expect("the session builds valid IR");
    }

    #[test]
    fn an_unresolved_value_is_reported_by_name() {
        let (mut stage, _) = stage_with_a_value();
        let mut placeholder = None;
        let err = stage
            .with_builder(|b| placeholder = Some(b.block_argument().index(0)))
            .expect_err("an unresolved placeholder cannot be finalized");
        assert_eq!(
            err,
            FinalizeError::UnresolvedSSA(placeholder.expect("the session ran"))
        );
    }

    #[derive(Debug, PartialEq)]
    enum SessionError {
        Emission,
        Finalize(FinalizeError),
    }

    impl From<FinalizeError> for SessionError {
        fn from(error: FinalizeError) -> Self {
            SessionError::Finalize(error)
        }
    }

    #[test]
    fn a_failing_session_reports_its_own_error_first() {
        let (mut stage, _) = stage_with_a_value();
        let failed: Result<(), SessionError> = stage.try_with_builder(|b| {
            b.block_argument().index(0);
            Err(SessionError::Emission)
        });
        assert_eq!(failed, Err(SessionError::Emission));
        let mut placeholder = None;
        let unresolved: Result<(), SessionError> = stage.try_with_builder(|b| {
            placeholder = Some(b.block_argument().index(0));
            Ok(())
        });
        assert_eq!(
            unresolved,
            Err(SessionError::Finalize(FinalizeError::UnresolvedSSA(
                placeholder.expect("the session ran")
            )))
        );
    }

    #[test]
    fn a_rolled_back_savepoint_leaves_nothing_to_report() {
        let (mut stage, x) = stage_with_a_value();
        let mut kept = None;
        let mut discarded = None;
        let lengths = |s: &StageInfo<TestLang>| {
            (
                s.ssa_arena().len(),
                s.statement_arena().len(),
                s.block_arena().len(),
            )
        };
        let before = lengths(&stage);
        stage
            .with_builder(|b| {
                kept = Some(b.statement().definition(TestLang::Use(x)).new());
                let savepoint = b.savepoint();
                // A reader of a placeholder that is never resolved would
                // fail the end-of-session check.
                let placeholder = b.block_argument().index(0);
                let reader = b.statement().definition(TestLang::Use(placeholder)).new();
                let block = b.block().new();
                // Older items written after the savepoint are restored.
                b.ssa_mut(x).expect("x is live").set_ty(TestType::Any);
                b.inner.nodes.statements[kept.expect("built")].definition =
                    TestLang::Use(placeholder);
                discarded = Some((placeholder, reader, block));
                b.rollback_to(savepoint);
                assert_eq!(b.next_ssa_id(), placeholder, "ids are reused");
            })
            .expect("nothing rolled back is checked");
        let (placeholder, reader, block) = discarded.expect("the session ran");
        assert!(placeholder.get_info(&stage).is_none());
        assert!(stage.statement_arena().get(reader).is_none());
        assert!(stage.block_arena().get(block).is_none());
        assert_eq!(lengths(&stage), (before.0, before.1 + 1, before.2));
        let kept = kept.expect("the session ran");
        assert_eq!(stage.statement_arena()[kept].definition, TestLang::Use(x));
        assert_eq!(x.expect_info(&stage).ty(), &TestType::I32);
        assert_eq!(x.get_info(&stage).map(|info| info.uses().len()), Some(2));
        crate::verify_derived(&stage).expect("mirrors match the IR");
        stage
            .with_builder(|_| ())
            .expect("a later session finds nothing to report");
    }

    #[test]
    fn a_released_savepoint_is_undone_with_its_failed_session() {
        let (mut stage, x) = stage_with_a_value();
        let before = format!("{:?}", (&stage.nodes.statements, &stage.ssas));
        stage
            .with_builder(|b| {
                let savepoint = b.savepoint();
                b.ssa_mut(x).expect("x is live").set_ty(TestType::Any);
                b.statement().definition(TestLang::Use(x)).new();
                b.release(savepoint);
                b.block_argument().index(0);
            })
            .expect_err("the placeholder is never resolved");
        assert_eq!(x.expect_info(&stage).ty(), &TestType::I32);
        assert_eq!(
            format!("{:?}", (&stage.nodes.statements, &stage.ssas)),
            before
        );
    }

    // Outside this crate a session cannot replace the builder it is lent:
    // the `Builder` handle gives out no `&mut BuilderStageInfo`. The
    // end-of-session check backs that up; these tests reach the builder
    // through the handle's crate-private field to exercise it.

    #[test]
    #[should_panic(expected = "the builder lent to this session was replaced")]
    fn a_session_that_takes_its_builder_panics() {
        let (mut stage, x) = stage_with_a_value();
        let _ = stage.with_builder(|b| {
            b.statement().definition(TestLang::Use(x)).new();
            drop(std::mem::take(b.inner));
        });
    }

    #[test]
    fn a_builder_assigned_over_before_a_panic_resumes_that_panic() {
        let (mut stage, _) = stage_with_a_value();
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = stage.with_builder(|b| {
                *b.inner = crate::BuilderStageInfo::default();
                panic!("construction failed halfway");
            });
        }));
        let payload = caught.expect_err("the panic must not be swallowed");
        assert_eq!(
            payload.downcast_ref::<&'static str>(),
            Some(&"construction failed halfway"),
            "the original panic resumes, not a second one"
        );
        // The original IR left with the replaced builder: the stage is empty.
        assert_eq!(stage.statement_arena().len(), 0);
        assert_eq!(stage.ssa_arena().len(), 0);
    }

    #[test]
    #[should_panic(expected = "the builder lent to this session was replaced")]
    fn a_failing_session_that_assigns_over_its_builder_panics() {
        let (mut stage, _) = stage_with_a_value();
        let _: Result<(), FinalizeError> = stage.try_with_builder(|b| {
            *b.inner = crate::BuilderStageInfo::default();
            Err(FinalizeError::MalformedIR(Vec::new()))
        });
    }

    #[test]
    #[should_panic(expected = "the builder lent to this session was replaced")]
    fn swapping_the_builders_of_two_nested_sessions_panics() {
        let (mut first, _) = stage_with_a_value();
        let (mut second, _) = stage_with_a_value();
        let _ = first.with_builder(|a| {
            let _ = second.with_builder(|b| std::mem::swap(a.inner, b.inner));
        });
    }

    #[test]
    #[should_panic(expected = "the builder lent to this session was replaced")]
    fn swapping_in_a_builder_made_outside_the_session_panics() {
        let (mut stage, _) = stage_with_a_value();
        let mut outside = crate::BuilderStageInfo::from(stage.clone());
        let _ = stage.with_builder(|b| std::mem::swap(b.inner, &mut outside));
    }

    /// A clone of the builder's arenas carries none of its open frames.
    /// Put in place of the builder, it must not pass for the builder the
    /// session lent, or the session would commit without the original SSA
    /// arena.
    #[test]
    #[should_panic(expected = "the builder lent to this session was replaced")]
    fn a_clone_of_the_builders_arenas_put_in_its_place_panics() {
        let (mut stage, _) = stage_with_a_value();
        let _ = stage.with_builder(|b| {
            let mut copy = StageInfo::default();
            *copy = b.inner.nodes.clone();
            *b.inner = crate::BuilderStageInfo::from(copy);
        });
    }

    #[test]
    fn only_a_new_value_can_hold_a_placeholder() {
        let (mut stage, x) = stage_with_a_value();
        stage
            .with_builder(|b| {
                assert!(b.new_ssa_mut(x).is_none(), "{x} is the stage's own value");
                let placeholder = b.block_argument().index(0);
                assert!(b.new_ssa_mut(placeholder).is_some());
                let reader = b.statement().definition(TestLang::Use(placeholder)).new();
                b.block().argument(TestType::I32).stmt(reader).new();
            })
            .expect("the session builds valid IR");
    }
}

// ---------------------------------------------------------------------------
// `StageInfo::with_builder` panic safety
// ---------------------------------------------------------------------------

#[test]
fn a_panic_inside_with_builder_undoes_the_session() {
    let mut stage: StageInfo<LangA> = StageInfo::default();
    stage
        .with_builder(|b| {
            b.statement().definition(LangA).new();
            b.statement().definition(LangA).new();
        })
        .expect("the session builds valid IR");
    assert_eq!(stage.statement_arena().len(), 2);

    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        stage.with_builder(|b| {
            b.statement().definition(LangA).new();
            panic!("construction failed halfway");
        })
    }));

    // The panic still reaches the caller, payload intact.
    let payload = caught.expect_err("the panic must not be swallowed");
    assert_eq!(
        payload.downcast_ref::<&'static str>(),
        Some(&"construction failed halfway")
    );

    // The outward conversion leaves a `Default` behind. Keeping it would make
    // the stage look like a program that compiled to nothing. Instead the
    // stage is put back as it was before the session.
    assert_eq!(
        stage.statement_arena().len(),
        2,
        "a panic must neither empty the stage nor keep a partial session"
    );
}

impl crate::HasModuleSymbols for LangA {}

impl crate::HasModuleSymbols for LangB {}
