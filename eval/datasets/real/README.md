# Real evaluation data (never committed)

This folder holds evaluation data from real professionals. **Everything here except this README is git-ignored.** Real documents never leave the volunteer's machine. Only scores are shared.

## How to collect real questions (Phase 0, Week 1)

Goal: **5–10 professionals × 10–20 questions each** (lawyers, CAs, consultants).

### Ask each volunteer
1. "Think of the last 10 times you searched your files or emails for something. What were you looking for?"
2. "Write each one as the question you'd ask an assistant."
3. "For each, which file(s) hold the answer, and what is the answer?"
4. "Which of these would be a disaster if the answer were wrong?" (→ high-stakes flag)

### Record format (`<volunteer-id>/questions.jsonl`, same as synthetic)
```json
{"id": "r001", "type": "lookup", "lang": "en", "question": "What is the notice period in the Acme MSA?",
 "answer": "60 days", "source_groups": [["contracts/acme_msa_2025.pdf"]], "high_stakes": true}
```
Types: `lookup`, `temporal`, `numeric`, `multi_hop`, `global`, `multilingual`, `unanswerable`.

### Privacy rules
- Volunteers run the harness **on their own machine** against their own folder
- Paths may be anonymized (`client_a/contract_1.pdf`); answers may be replaced by hashes if sensitive
- Share only the generated report numbers, never documents or questions containing client names, unless the volunteer explicitly agrees
- Written consent from each volunteer before collection
