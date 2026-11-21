use mlua::{Lua, LuaOptions, StdLib, Value};

use super::{budget::InstructionBudget, error::LuaError};

pub fn sandboxed_state(memory_limit: usize, budget: &InstructionBudget) -> Result<Lua, LuaError> {
    let lua = Lua::new_with(
        StdLib::COROUTINE | StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8,
        LuaOptions::new().catch_rust_panics(false),
    )?;
    lua.set_memory_limit(memory_limit)?;
    let globals = lua.globals();
    globals.raw_set("print", Value::Nil)?;
    globals.raw_set("dofile", Value::Nil)?;
    globals.raw_set("loadfile", Value::Nil)?;
    let math: mlua::Table = globals.raw_get("math")?;
    math.raw_set("random", Value::Nil)?;
    math.raw_set("randomseed", Value::Nil)?;
    budget.install(&lua)?;
    Ok(lua)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::{Arc, atomic::AtomicBool};

    use super::{super::budget::InstructionBudget, sandboxed_state};

    fn state() -> mlua::Lua {
        let budget = InstructionBudget::new(10_000_000, Arc::new(AtomicBool::new(false)));
        sandboxed_state(8 << 20, &budget).unwrap()
    }

    #[test]
    fn ambient_libraries_are_absent() {
        let lua = state();
        for name in ["os", "io", "package", "debug", "require", "print", "dofile", "loadfile"] {
            let value: mlua::Value = lua.globals().raw_get(name).unwrap();
            assert!(matches!(value, mlua::Value::Nil), "{name} must be absent");
        }
    }

    #[test]
    fn randomness_is_absent() {
        let lua = state();
        let math: mlua::Table = lua.globals().raw_get("math").unwrap();
        for name in ["random", "randomseed"] {
            let value: mlua::Value = math.raw_get(name).unwrap();
            assert!(matches!(value, mlua::Value::Nil), "math.{name} must be absent");
        }
        assert!(lua.load("return math.random()").eval::<mlua::Value>().is_err());
    }

    #[test]
    fn useful_libraries_remain() {
        let lua = state();
        let text: String = lua
            .load(r#"return string.format("%d", #table.pack(1, 2, 3))"#)
            .eval()
            .unwrap();
        assert_eq!(text, "3");
        let co: mlua::Thread = lua
            .load("return coroutine.create(function() coroutine.yield(7) end)")
            .eval()
            .unwrap();
        let value: i64 = lua
            .load("local ok, v = coroutine.resume(...) return v")
            .call(co)
            .unwrap();
        assert_eq!(value, 7);
    }

    #[test]
    fn the_memory_limit_bounds_allocation() {
        let budget = InstructionBudget::new(1_000_000_000, Arc::new(AtomicBool::new(false)));
        let lua = sandboxed_state(1 << 20, &budget).unwrap();
        let result = lua
            .load("local t = {} for i = 1, 1000000 do t[i] = string.rep('x', 64) end")
            .exec();
        assert!(result.is_err());
    }
}