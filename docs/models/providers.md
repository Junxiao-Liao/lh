# Providers

A provider is the service that runs the model. These are built in:

| Provider | Key in the environment |
|---|---|
| Anthropic | `ANTHROPIC_API_KEY` |
| OpenAI | `OPENAI_API_KEY` |
| Gemini | `GEMINI_API_KEY` |
| OpenRouter | `OPENROUTER_API_KEY` |

## Connect

`/login` lists the providers. Choose one, then enter an API key or sign in with the browser, depending on the provider. If the variable above is set, the provider is already connected.

From the shell: `lh login`.

## Add another provider

Any service with a compatible API works, also a local one. In `/login`, choose `+ Add custom provider`:

| Field | Example |
|---|---|
| Provider ID | `ollama` |
| API format | Chat Completions, Responses, Messages or Gemini |
| Base URL | `http://127.0.0.1:11434/v1` |
| Authentication | API key or none |
| Models | Model IDs separated by commas; empty for all the service lists |

## Disconnect

`/logout` removes a saved key or sign-in.
