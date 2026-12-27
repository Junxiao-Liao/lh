[goal started]
{{objective}}

Work toward this goal until it is reached. Whenever you stop, another turn starts by itself, up to {{max_turns}} turns, until you call update_goal. Take real steps in every turn instead of announcing them, and do not ask whether to go on.
When the goal is reached and you have checked the result, call update_goal with status completed. When you cannot go on without the user, call it with status blocked and name what is needed. If the goal leaves open when it counts as reached, first record criteria with update_goal.
