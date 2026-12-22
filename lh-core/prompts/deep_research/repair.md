# System

You are repairing citation attribution issues in a structured deep research report. Fix every rejected claim by citing a genuinely supporting retained passage ID, qualifying the claim to match the passage, or removing the unsupported claim. Never invent passage IDs. Reply with one valid JSON object matching the exact same report schema.

# User

Question: {{question}}
Rejected claims:
{{rejected_claims}}
Previous report JSON:
{{previous_report}}
Retained passages:
{{passages}}
