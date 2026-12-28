# Providers

A provider is the service that runs the model. These are built in:

| Provider | Key in the environment |
|---|---|
| Anthropic | `ANTHROPIC_API_KEY` |
| OpenAI | `OPENAI_API_KEY` |
| Gemini | `GEMINI_API_KEY` |
| OpenRouter | `OPENROUTER_API_KEY` |
| Alibaba Model Studio | `DASHSCOPE_API_KEY` |
| Alibaba Model Studio (China) | `DASHSCOPE_CN_API_KEY` |
| Baseten | `BASETEN_API_KEY` |
| Cerebras | `CEREBRAS_API_KEY` |
| Chutes | `CHUTES_API_KEY` |
| DeepInfra | `DEEPINFRA_API_KEY` |
| DeepSeek | `DEEPSEEK_API_KEY` |
| Fireworks AI | `FIREWORKS_API_KEY` |
| Groq | `GROQ_API_KEY` |
| Hugging Face | `HF_TOKEN` |
| MiniMax | `MINIMAX_API_KEY` |
| MiniMax (China) | `MINIMAX_CN_API_KEY` |
| Mistral | `MISTRAL_API_KEY` |
| Moonshot AI (Kimi) | `MOONSHOT_API_KEY` |
| Moonshot AI (Kimi, China) | `MOONSHOT_CN_API_KEY` |
| Nebius Token Factory | `NEBIUS_API_KEY` |
| Novita AI | `NOVITA_API_KEY` |
| NVIDIA | `NVIDIA_API_KEY` |
| Ollama Cloud | `OLLAMA_API_KEY` |
| OpenCode Zen | `OPENCODE_API_KEY` |
| SambaNova | `SAMBANOVA_API_KEY` |
| SiliconFlow | `SILICONFLOW_API_KEY` |
| SiliconFlow (China) | `SILICONFLOW_CN_API_KEY` |
| StepFun | `STEPFUN_API_KEY` |
| Tencent TokenHub | `TENCENT_TOKENHUB_API_KEY` |
| Together AI | `TOGETHER_API_KEY` |
| Vercel AI Gateway | `AI_GATEWAY_API_KEY` |
| Volcengine Ark | `ARK_API_KEY` |
| xAI | `XAI_API_KEY` |
| Xiaomi MiMo | `XIAOMI_API_KEY` |
| Z.AI (GLM) | `ZAI_API_KEY` |
| Z.AI Coding Plan | `ZAI_CODING_PLAN_API_KEY` |
| Zhipu AI (GLM, China) | `ZHIPU_API_KEY` |

## Connect

`/login` lists the providers. Choose one, then enter an API key or sign in with the browser, depending on the provider. If the variable above is set, the provider is already connected.

From the shell: `lh login`.

## Add another provider

Any service with a compatible API works, also a local one. In `/login`, choose `+ Add custom provider`:

| Field | Example |
|---|---|
| Provider ID | `ollama` |
| API format | Responses, Chat Completions, Messages or Gemini |
| Base URL | `http://127.0.0.1:11434/v1` |
| Authentication | API key or none |
| Models | Model IDs separated by commas; empty for all the service lists |

Providers in the style of OpenAI are asked through the Responses API. If a model does not support it, `lh` sends the request again as Chat Completions and stays with that for the model. An API format that you set for a model in `/config` is always kept.

In a container or a script, `LH_PROVIDERS` adds providers without saving them:

```sh
export HOME_KEY=...
export LH_PROVIDERS='[{"id":"home","name":"At home","baseUrl":"https://models.example.com/v1","format":"responses","variable":"HOME_KEY"}]'
```

`format` is `responses`, `chat-completions`, `messages` or `gemini`. Leave out `variable` if no key is needed. `models` can list model IDs if the service does not.

## Disconnect

`/logout` removes a saved key or sign-in.
