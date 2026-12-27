# Provider errors

A request to a provider can fail. What happens depends on the reason.

| Reason | What `lh` does |
|---|---|
| No network, or an error of the server | Tries again with longer and longer pauses |
| Rate limit | Waits until the time the provider names and shows it |
| Request too large | Compacts the conversation and sends it again |
| Quota used up, wrong key, unknown model | Ends the turn with a message |

When requests to a provider keep failing, `lh` pauses all requests to it for a while.

`Esc` ends the waiting. The conversation is not lost: send a message to go on, or choose another model first.
