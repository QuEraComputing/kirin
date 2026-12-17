#[test]
fn test_program_function_print() {
    let mut program: Program<kirin_ir::StageInfo<SimpleLanguage>> = Program::new();
    let func = program.function().name("foo").new().unwrap();

    // --- Stage A: a simple function with one constant ---
    let stage0_id = program
        .add_stage()
        .stage(kirin_ir::StageInfo::default())
        .name("A")
        .new();
    let sf0 = program
        .staged_function()
        .func(func)
        .stage(stage0_id)
        .signature(kirin_ir::Signature::new().takes([SimpleType::I64]).returns(SimpleType::I64))
        .new()
        .unwrap();

    program.stage_mut(stage0_id).unwrap().with_builder(|ctx0| {
        let a = SimpleLanguage::op_constant(ctx0, 42i64);
        let ret = SimpleLanguage::op_return(ctx0, a.result);
        let block = ctx0.block().stmt(a).terminator(ret).new();
        let body = ctx0.cfg().add_block(block).new();
        let fdef = SimpleLanguage::op_function(ctx0, body, kirin_ir::Signature::new().takes([SimpleType::I64]).returns(SimpleType::I64));
        ctx0.specialize()
            .staged_func(sf0)
            .definition(fdef)
            .new()
            .unwrap();
    })
        .expect("the session builds valid IR");

    // --- Stage B: a different version with two constants ---
    let stage1_id = program
        .add_stage()
        .stage(kirin_ir::StageInfo::default())
        .name("B")
        .new();
    let sf1 = program
        .staged_function()
        .func(func)
        .stage(stage1_id)
        .signature(kirin_ir::Signature::new().takes([SimpleType::I64]).returns(SimpleType::I64))
        .new()
        .unwrap();

    program.stage_mut(stage1_id).unwrap().with_builder(|ctx1| {
        let a = SimpleLanguage::op_constant(ctx1, 10i64);
        let b = SimpleLanguage::op_constant(ctx1, 20i64);
        let c = SimpleLanguage::op_add(ctx1, a.result, b.result);
        let ret = SimpleLanguage::op_return(ctx1, c.result);
        let block = ctx1.block().stmt(a).stmt(b).stmt(c).terminator(ret).new();
        let body = ctx1.cfg().add_block(block).new();
        let fdef = SimpleLanguage::op_function(ctx1, body, kirin_ir::Signature::new().takes([SimpleType::I64]).returns(SimpleType::I64));
        ctx1.specialize()
            .staged_func(sf1)
            .definition(fdef)
            .new()
            .unwrap();
    })
        .expect("the session builds valid IR");

    // Print the function across both stages
    let output = PrintExt::sprint(&func, &program);
    insta::assert_snapshot!(output);
}

#[test]
fn test_program_unnamed_stage() {
    let mut program: Program<kirin_ir::StageInfo<SimpleLanguage>> = Program::new();
    let func = program.function().name("bar").new().unwrap();

    // --- Unnamed stage (no .name() call) ---
    let stage_id = program
        .add_stage()
        .stage(kirin_ir::StageInfo::default())
        .new();
    let sf = program
        .staged_function()
        .func(func)
        .stage(stage_id)
        .signature(kirin_ir::Signature::new().takes([SimpleType::I64, SimpleType::F64]).returns(SimpleType::I64))
        .new()
        .unwrap();

    program.stage_mut(stage_id).unwrap().with_builder(|ctx| {
        let a = SimpleLanguage::op_constant(ctx, 7i64);
        let ret = SimpleLanguage::op_return(ctx, a.result);
        let block = ctx.block().stmt(a).terminator(ret).new();
        let body = ctx.cfg().add_block(block).new();
        let fdef = SimpleLanguage::op_function(ctx, body, kirin_ir::Signature::new().takes([SimpleType::I64, SimpleType::F64]).returns(SimpleType::I64));
        ctx.specialize()
            .staged_func(sf)
            .definition(fdef)
            .new()
            .unwrap();
    })
        .expect("the session builds valid IR");

    // Should fall back to numeric symbol form: "stage @0"
    let output = PrintExt::sprint(&func, &program);
    insta::assert_snapshot!(output);
}

#[test]
fn test_program_staged_function_no_specialization() {
    let mut program: Program<kirin_ir::StageInfo<SimpleLanguage>> = Program::new();
    let func = program.function().name("extern_fn").new().unwrap();

    // Stage with a named stage but no specialization (declaration-only)
    let stage_id = program
        .add_stage()
        .stage(kirin_ir::StageInfo::default())
        .name("host")
        .new();
    let _sf = program
        .staged_function()
        .func(func)
        .stage(stage_id)
        .signature(kirin_ir::Signature::new().takes([SimpleType::I64]).returns(SimpleType::F64))
        .new()
        .unwrap();

    // No specialize() call — staged function has no body / specializations
    let output = PrintExt::sprint(&func, &program);
    insta::assert_snapshot!(output);
}

/// A stage a failed rewrite pass poisoned is reported, not silently skipped.
#[test]
fn test_program_marks_a_poisoned_stage_instead_of_dropping_it() {
    use kirin_ir::RewriteError;

    let mut program: Program<kirin_ir::StageInfo<SimpleLanguage>> = Program::new();
    let func = program.function().name("foo").new().unwrap();

    let add_stage =
        |program: &mut Program<kirin_ir::StageInfo<SimpleLanguage>>, name: &str, value: i64| {
            let stage_id = program
                .add_stage()
                .stage(kirin_ir::StageInfo::default())
                .name(name.to_string())
                .new();
            let sf = program
                .staged_function()
                .func(func)
                .stage(stage_id)
                .signature(kirin_ir::Signature::new().takes([SimpleType::I64]).returns(SimpleType::I64))
                .new()
                .unwrap();
            program.stage_mut(stage_id).unwrap().with_builder(|ctx| {
                let a = SimpleLanguage::op_constant(ctx, value);
                let ret = SimpleLanguage::op_return(ctx, a.result);
                let block = ctx.block().stmt(a).terminator(ret).new();
                let body = ctx.cfg().add_block(block).new();
                let fdef = SimpleLanguage::op_function(ctx, body, kirin_ir::Signature::new().takes([SimpleType::I64]).returns(SimpleType::I64));
                ctx.specialize().staged_func(sf).definition(fdef).new().unwrap();
            })
        .expect("the session builds valid IR");
            stage_id
        };

    let stage_a = add_stage(&mut program, "A", 42);
    let _stage_b = add_stage(&mut program, "B", 7);

    let _ = program.run_pass::<SimpleLanguage, _, (), _>(stage_a, |_| {
        Err(RewriteError::UnexpectedTerminator)
    });

    let output = PrintExt::sprint(&func, &program);
    assert!(
        output.contains("unavailable"),
        "the poisoned stage must be named in the output, got:\n{output}"
    );
    assert!(
        output.contains("constant 7"),
        "the surviving stage must still print, got:\n{output}"
    );
    assert!(
        !output.contains("constant 42"),
        "the poisoned stage must not be rendered, got:\n{output}"
    );
}
