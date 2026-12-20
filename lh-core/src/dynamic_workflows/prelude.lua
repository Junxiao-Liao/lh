-- The dynamic_workflow prelude: orchestration primitives as plain Lua. `agent`,
-- `parallel` and `pipeline` yield structured requests to the host scheduler,
-- which runs the children and resumes the script with their results. `phase`,
-- `log` and `budget` are bound host functions.

function agent(options)
  if type(options) == "string" then
    options = { prompt = options }
  end
  return coroutine.yield({ kind = "agent", options = options })
end

function parallel(thunks)
  return coroutine.yield({ kind = "parallel", thunks = thunks })
end

function pipeline(items, stages)
  return coroutine.yield({ kind = "pipeline", items = items, stages = stages })
end