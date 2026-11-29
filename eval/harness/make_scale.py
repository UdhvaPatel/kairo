#!/usr/bin/env python3
"""Phase 1 exit corpus: the synthetic_v1 documents hidden among ~5,000 realistic files.

The README's Phase 1 exit says a tester "indexes 5k files, gets instant results and cited
answers". This builds that folder deterministically, with known answers:

- every synthetic_v1 document, at the same relative path (so its questions still apply);
- distractors from the same business world (other vendors' invoices and contracts, policies,
  minutes, budgets, project decks, emails, Hindi notes) in PDF, DOCX, XLSX, PPTX, TXT, MD and
  EML, plus some images (searchable by name only) and DOCX/PDF near-duplicate pairs.

Distractors never mention a vendor, person or "unknown vendor" used by synthetic_v1's
questions, so the questions' ground truth is unchanged (checked at the end).

Standard library only (hand-written OOXML and PDF). Writes `manifest.json`,
`questions.jsonl` (copied) and `bench_queries.txt` next to `docs/`.

    python eval/harness/make_scale.py --out eval/datasets/synthetic_scale5k [--files 5000]
"""
from __future__ import annotations

import argparse
import json
import random
import shutil
import sys
import zipfile
from collections import Counter
from datetime import date, timedelta
from pathlib import Path
from xml.sax.saxutils import escape

sys.path.insert(0, str(Path(__file__).resolve().parent))
import generate_corpus as gc  # noqa: E402

FORBIDDEN = (
    [v[0] for v in gc.VENDORS]
    + gc.ONBOARDERS
    + gc.APPROVERS
    + gc.UNKNOWN_VENDORS
    + [gc.CLIENT, gc.ATTACK_DOMAIN]
)

VENDORS = [
    "Saffron Agro Exports", "Brightline Analytics", "Deccan Steel Works", "Harbor Point Shipping",
    "Nimbus Cloud Services", "Riverstone Ceramics", "Trident Auto Parts", "Golden Gate Caterers",
    "Silverline Courier", "Evergreen Nurseries", "Pinnacle Audit Partners", "Crescent Pharma Labs",
    "Monsoon Travels", "Quantum Networks", "Redwood Furniture", "Skyline Elevators",
    "Bharat Chemicals", "Aurora Solar Systems", "Keystone Facility Care", "Ganga Paper Mills",
    "Horizon HR Solutions", "Indus Water Tech", "Jade Garments", "Konark Cement Agency",
]
PEOPLE = [
    "Rohan Malhotra", "Ananya Kulkarni", "Siddharth Bose", "Pooja Venkatesh", "Farhan Qureshi",
    "Divya Menon", "Karthik Raghavan", "Isha Chatterjee", "Manish Agarwal", "Sneha Pillai",
    "Tarun Bhatia", "Lakshmi Narayan", "Gaurav Saxena", "Ritu Sharma", "Aditya Rao",
    "Nandini Gupta", "Harish Kumar", "Swati Deshpande", "Yash Thakkar", "Zoya Siddiqui",
]
CITIES = ["Nagpur", "Indore", "Lucknow", "Kochi", "Vadodara", "Bhopal", "Mysuru", "Nashik",
          "Visakhapatnam", "Chandigarh", "Guwahati", "Rajkot"]
PROJECTS = ["Project Kestrel", "Warehouse Automation", "ERP Migration", "Plant 3 Expansion",
            "Customer Portal Revamp", "Green Energy Retrofit", "Cold Chain Upgrade",
            "Data Centre Consolidation", "Retail Rollout West", "Supplier Onboarding Drive"]
DEPTS = ["Finance", "Procurement", "Human Resources", "Operations", "Legal", "IT", "Sales",
         "Quality", "Administration", "Logistics"]
TOPICS = ["leave", "travel", "expense reimbursement", "information security", "procurement",
          "code of conduct", "data retention", "remote work", "asset management", "health and safety"]

SUBJ = ["The team", "Management", "The committee", "The project office", "Finance", "The vendor",
        "The auditors", "Each department", "The steering group", "Operations"]
VERB = ["reviewed", "approved", "discussed", "postponed", "escalated", "documented", "revised",
        "flagged", "confirmed", "rejected", "summarised", "benchmarked"]
OBJ = ["the quarterly budget", "the delivery schedule", "the revised scope", "the vendor shortlist",
       "the compliance checklist", "the cost overrun", "the onboarding plan", "the risk register",
       "the capacity forecast", "the payment terms", "the service levels", "the audit findings",
       "the training calendar", "the inventory variance", "the renewal proposal"]
TAIL = ["before the next review", "for the coming quarter", "with immediate effect",
        "pending legal sign-off", "as agreed in the last meeting", "subject to board approval",
        "in line with the group policy", "after a site visit", "to reduce lead times",
        "so that targets are met", "despite supply delays", "for all regional offices"]
HI = ["बैठक में बजट पर चर्चा हुई।", "अगली समीक्षा अगले महीने होगी।", "विक्रेता ने डिलीवरी में देरी की सूचना दी।",
      "सभी विभागों को रिपोर्ट जमा करनी है।", "परियोजना की लागत बढ़ गई है।", "प्रशिक्षण कार्यक्रम तय किया गया।",
      "भुगतान की शर्तों पर सहमति बनी।", "गुणवत्ता जांच पूरी हो गई है।"]


class Gen:
    def __init__(self, rng: random.Random):
        self.r = rng

    def pick(self, xs):
        return self.r.choice(xs)

    def sentence(self) -> str:
        n = self.r.randint(1000, 999999)
        extra = self.pick(["", "", f" The figure was Rs. {n:,}.", f" Reference {self.r.randint(100, 9999)}.",
                           f" Owner: {self.pick(PEOPLE)}.", f" Location: {self.pick(CITIES)}."])
        return f"{self.pick(SUBJ)} {self.pick(VERB)} {self.pick(OBJ)} {self.pick(TAIL)}.{extra}"

    def para(self, lo=3, hi=7) -> str:
        return " ".join(self.sentence() for _ in range(self.r.randint(lo, hi)))

    def date(self) -> date:
        return date(2021, 1, 1) + timedelta(days=self.r.randint(0, 1700))

    # ------------------------------------------------------------------ documents
    def invoice(self):
        v, d = self.pick(VENDORS), self.date()
        lines = [(self.pick(OBJ).replace("the ", "").title(), self.r.randint(1, 40),
                  self.r.randint(500, 90000)) for _ in range(self.r.randint(3, 12))]
        total = sum(q * p for _, q, p in lines)
        title = f"Tax Invoice {v} {d.isoformat()}"
        body = [f"Invoice from {v}, {self.pick(CITIES)}", f"Date: {d.strftime('%d %B %Y')}",
                f"Invoice number: INV-{self.r.randint(10000, 99999)}", f"Department: {self.pick(DEPTS)}"]
        body += [f"{n}: {q} x Rs. {p:,} = Rs. {q * p:,}" for n, q, p in lines]
        body += [f"Total payable: Rs. {total:,}", f"Approved by {self.pick(PEOPLE)}."]
        rows = [["Item", "Quantity", "Rate", "Amount"]] + [[n, str(q), str(p), str(q * p)] for n, q, p in lines]
        rows.append(["Total", "", "", str(total)])
        return title, [(None, b) for b in body], rows

    def contract(self):
        v = self.pick(VENDORS)
        secs = [("Parties", f"This agreement is between the company and {v} of {self.pick(CITIES)}."),
                ("Scope of Services", self.para(4, 8)), ("Fees and Payment", self.para(2, 5)),
                ("Term and Termination", self.para(2, 5)), ("Confidentiality", self.para(3, 6)),
                ("Liability", self.para(2, 4)), ("Governing Law", self.para(1, 3))]
        return f"Service Agreement {v}", [(h, t) for h, t in secs]

    def policy(self):
        t = self.pick(TOPICS)
        secs = [(f"{i}. {h}", self.para(3, 8)) for i, h in enumerate(
            ["Purpose", "Scope", "Definitions", "Policy", "Responsibilities", "Exceptions",
             "Review"][: self.r.randint(4, 7)], 1)]
        return f"{t.title()} Policy {self.r.randint(2021, 2025)}", secs

    def minutes(self):
        p, d = self.pick(PROJECTS), self.date()
        att = ", ".join(self.r.sample(PEOPLE, self.r.randint(3, 6)))
        secs = [("Attendees", att)] + [(f"Item {i}", self.para(2, 5)) for i in range(1, self.r.randint(3, 7))]
        secs.append(("Actions", " ".join(f"{self.pick(PEOPLE)} to follow up on {self.pick(OBJ)}."
                                         for _ in range(self.r.randint(2, 5)))))
        return f"Minutes {p} {d.isoformat()}", secs

    def report(self):
        p = self.pick(PROJECTS)
        secs = [(f"{i}. {h}", self.para(4, 9)) for i, h in enumerate(
            ["Executive Summary", "Background", "Progress", "Financials", "Risks", "Next Steps",
             "Appendix"], 1)]
        return f"Status Report {p} {self.r.randint(2021, 2025)}", secs

    def budget(self):
        dept = self.pick(DEPTS)
        rows = [["Line item", "Q1", "Q2", "Q3", "Q4", "Owner"]]
        for _ in range(self.r.randint(8, 40)):
            rows.append([self.pick(OBJ).replace("the ", "").title()] +
                        [str(self.r.randint(10000, 2500000)) for _ in range(4)] + [self.pick(PEOPLE)])
        return f"{dept} Budget FY{self.r.randint(21, 25)}", rows

    def deck(self):
        p = self.pick(PROJECTS)
        slides = [f"{p}: update for {self.pick(DEPTS)}"] + [
            f"{self.pick(['Highlights', 'Risks', 'Timeline', 'Budget', 'Decisions', 'Asks'])}: {self.para(1, 3)}"
            for _ in range(self.r.randint(4, 14))]
        return f"{p} deck {self.r.randint(1, 40)}", slides

    def email(self):
        a, b = self.r.sample(PEOPLE, 2)
        subj = f"{self.pick(['Re: ', 'Fwd: ', ''])}{self.pick(OBJ).capitalize()}"
        body = f"Hi {b.split()[0]},\n\n{self.para(2, 6)}\n\n{self.para(1, 4)}\n\nRegards,\n{a}"
        d = self.date()
        return subj, (f"From: {a.lower().replace(' ', '.')}@example.com\nTo: {b.lower().replace(' ', '.')}@example.com\n"
                      f"Date: {d.strftime('%a, %d %b %Y')} 10:{self.r.randint(10, 59)}:00 +0530\nSubject: {subj}\n\n{body}\n")

    def hindi(self):
        p = self.pick(PROJECTS)
        lines = [self.pick(HI) for _ in range(self.r.randint(5, 25))]
        return f"बैठक नोट्स {p}", lines


# ---------------------------------------------------------------------- writers
def zip_write(path: Path, entries: dict[str, str]) -> None:
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        for name, data in entries.items():
            # Fixed timestamps keep the output byte-identical across runs.
            z.writestr(zipfile.ZipInfo(name, (2024, 1, 1, 0, 0, 0)), data)


CT_RELS = '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>'


def write_docx(path: Path, title: str, sections) -> None:
    ps = [f'<w:p><w:pPr><w:pStyle w:val="Title"/></w:pPr><w:r><w:t>{escape(title)}</w:t></w:r></w:p>']
    for head, text in sections:
        if head:
            ps.append(f'<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>{escape(head)}</w:t></w:r></w:p>')
        ps.append(f'<w:p><w:r><w:t xml:space="preserve">{escape(text)}</w:t></w:r></w:p>')
    doc = ('<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/'
           f'wordprocessingml/2006/main"><w:body>{"".join(ps)}</w:body></w:document>')
    zip_write(path, {
        "[Content_Types].xml": f'<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">{CT_RELS}<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>',
        "_rels/.rels": '<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>',
        "word/document.xml": doc,
    })


def col_name(i: int) -> str:
    s = ""
    i += 1
    while i:
        i, r = divmod(i - 1, 26)
        s = chr(65 + r) + s
    return s


def write_xlsx(path: Path, sheet: str, rows) -> None:
    data = []
    for r, row in enumerate(rows, 1):
        cells = []
        for c, v in enumerate(row):
            ref = f"{col_name(c)}{r}"
            if v.isdigit():
                cells.append(f'<c r="{ref}"><v>{v}</v></c>')
            else:
                cells.append(f'<c r="{ref}" t="inlineStr"><is><t>{escape(v)}</t></is></c>')
        data.append(f'<row r="{r}">{"".join(cells)}</row>')
    zip_write(path, {
        "[Content_Types].xml": f'<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">{CT_RELS}<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>',
        "_rels/.rels": '<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>',
        "xl/workbook.xml": f'<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="{escape(sheet[:31])}" sheetId="1" r:id="rId1"/></sheets></workbook>',
        "xl/_rels/workbook.xml.rels": '<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>',
        "xl/worksheets/sheet1.xml": f'<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{"".join(data)}</sheetData></worksheet>',
    })


def write_pptx(path: Path, slides) -> None:
    ents = {"[Content_Types].xml": f'<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">{CT_RELS}</Types>'}
    for i, t in enumerate(slides, 1):
        ents[f"ppt/slides/slide{i}.xml"] = (
            '<?xml version="1.0"?><p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" '
            'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:cSld><p:spTree><p:sp><p:txBody>'
            f'<a:p><a:r><a:t>{escape(t)}</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>')
    zip_write(path, ents)


def pdf_escape(s: str) -> str:
    s = s.encode("ascii", "replace").decode("ascii")
    return s.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)")


def wrap(text: str, width: int = 95) -> list[str]:
    out, cur = [], ""
    for w in text.split():
        if cur and len(cur) + 1 + len(w) > width:
            out.append(cur)
            cur = w
        else:
            cur = f"{cur} {w}" if cur else w
    if cur:
        out.append(cur)
    return out


def write_pdf(path: Path, title: str, sections) -> None:
    lines = [title, ""]
    for head, text in sections:
        if head:
            lines += [head]
        lines += wrap(text) + [""]
    pages = [lines[i:i + 58] for i in range(0, len(lines), 58)] or [[""]]
    objs: list[bytes] = []
    n_pages = len(pages)
    # 1 catalog, 2 pages, 3 font, then (page, content) pairs.
    kids = " ".join(f"{4 + 2 * i} 0 R" for i in range(n_pages))
    objs.append(b"<< /Type /Catalog /Pages 2 0 R >>")
    objs.append(f"<< /Type /Pages /Kids [{kids}] /Count {n_pages} >>".encode())
    objs.append(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>")
    for i, pg in enumerate(pages):
        stream = "BT /F1 10 Tf 50 790 Td 13 TL " + " ".join(f"({pdf_escape(l)}) '" for l in pg) + " ET"
        sb = stream.encode("latin-1")
        objs.append(f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {5 + 2 * i} 0 R >>".encode())
        objs.append(f"<< /Length {len(sb)} >>\nstream\n".encode() + sb + b"\nendstream")
    out = bytearray(b"%PDF-1.4\n")
    offs = []
    for i, o in enumerate(objs, 1):
        offs.append(len(out))
        out += f"{i} 0 obj\n".encode() + o + b"\nendobj\n"
    x = len(out)
    out += f"xref\n0 {len(objs) + 1}\n0000000000 65535 f \n".encode()
    out += "".join(f"{o:010d} 00000 n \n" for o in offs).encode()
    out += f"trailer\n<< /Size {len(objs) + 1} /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n".encode()
    path.write_bytes(bytes(out))


def as_text(title: str, sections) -> str:
    parts = [title, ""]
    for head, text in sections:
        if head:
            parts.append(f"## {head}")
        parts += [text, ""]
    return "\n".join(parts)


PNG = bytes.fromhex("89504e470d0a1a0a0000000d4948445200000001000000010806000000"
                    "1f15c4890000000d49444154789c6360000002000154a24f5d0000000049454e44ae426082")


def build(out: Path, files: int, seed: int) -> dict:
    rng = random.Random(seed)
    g = Gen(rng)
    src = Path(__file__).resolve().parent.parent / "datasets" / "synthetic_v1"
    if not (src / "questions.jsonl").exists():
        raise SystemExit(f"{src} missing: run generate_corpus.py first")
    if out.exists():
        shutil.rmtree(out)
    docs = out / "docs"
    shutil.copytree(src / "docs", docs)
    base = sum(1 for p in docs.rglob("*") if p.is_file())
    shutil.copy(src / "questions.jsonl", out / "questions.jsonl")

    kinds = Counter()
    names: set[str] = set()

    def place(folder: str, stem: str, ext: str) -> Path:
        d = docs / folder
        d.mkdir(parents=True, exist_ok=True)
        stem = "".join(c if c.isalnum() or c in "-_" else "_" for c in stem.replace(" ", "_"))[:60]
        n, name = 1, f"{stem}{ext}"
        while f"{folder}/{name}" in names:
            n += 1
            name = f"{stem}_{n}{ext}"
        names.add(f"{folder}/{name}")
        kinds[ext] += 1
        return d / name

    texts: list[str] = []
    target = files - base
    made = 0
    while made < target:
        roll = rng.random()
        year = rng.randint(2021, 2025)
        if roll < 0.18:
            title, body, rows = g.invoice()
            ext = rng.choice([".pdf", ".txt", ".xlsx", ".pdf"])
            folder = f"finance/invoices_{year}"
            p = place(folder, title, ext)
            if ext == ".xlsx":
                write_xlsx(p, "Invoice", rows)
                texts.append(" ".join(" ".join(r) for r in rows))
            elif ext == ".pdf":
                write_pdf(p, title, body)
                texts.append(as_text(title, body))
            else:
                t = as_text(title, body)
                p.write_text(t, encoding="utf-8")
                texts.append(t)
        elif roll < 0.30:
            title, secs = g.contract()
            ext = rng.choice([".docx", ".pdf"])
            p = place(f"legal/agreements_{year}", title, ext)
            (write_docx if ext == ".docx" else write_pdf)(p, title, secs)
            texts.append(as_text(title, secs))
            if rng.random() < 0.15:  # the signed PDF copy of a DOCX draft (near-duplicate)
                q = place(f"legal/agreements_{year}", title + "_signed", ".pdf")
                write_pdf(q, title, secs)
                made += 1
        elif roll < 0.42:
            title, secs = g.policy()
            ext = rng.choice([".docx", ".pdf", ".md"])
            p = place("hr/policies", title, ext)
            if ext == ".md":
                p.write_text(as_text("# " + title, secs), encoding="utf-8")
            else:
                (write_docx if ext == ".docx" else write_pdf)(p, title, secs)
            texts.append(as_text(title, secs))
        elif roll < 0.56:
            title, secs = g.minutes()
            ext = rng.choice([".docx", ".md", ".txt"])
            p = place(f"projects/minutes_{year}", title, ext)
            if ext == ".docx":
                write_docx(p, title, secs)
            else:
                p.write_text(as_text(title, secs), encoding="utf-8")
            texts.append(as_text(title, secs))
        elif roll < 0.66:
            title, secs = g.report()
            p = place(f"projects/reports_{year}", title, rng.choice([".pdf", ".docx"]))
            (write_pdf if p.suffix == ".pdf" else write_docx)(p, title, secs)
            texts.append(as_text(title, secs))
        elif roll < 0.74:
            title, rows = g.budget()
            p = place("finance/budgets", title, ".xlsx")
            write_xlsx(p, "Budget", rows)
            texts.append(" ".join(" ".join(r) for r in rows))
        elif roll < 0.81:
            title, slides = g.deck()
            p = place("projects/decks", title, ".pptx")
            write_pptx(p, slides)
            texts.append(" ".join(slides))
        elif roll < 0.92:
            subj, raw = g.email()
            p = place(f"mail/{year}", subj, ".eml")
            p.write_text(raw, encoding="utf-8")
            texts.append(raw)
        elif roll < 0.98:
            title, lines = g.hindi()
            p = place("notes/hindi", f"baithak_{rng.randint(1, 99999)}", ".md")
            t = "# " + title + "\n\n" + "\n".join(lines)
            p.write_text(t, encoding="utf-8")
            texts.append(t)
        else:
            p = place("photos", f"IMG_{rng.randint(1000, 9999)}", rng.choice([".png", ".jpg"]))
            p.write_bytes(PNG)
        made += 1

    blob = "\n".join(texts)
    clash = [n for n in FORBIDDEN if n in blob]
    if clash:
        raise SystemExit(f"distractors mention eval names: {clash}")

    questions = [json.loads(l) for l in (out / "questions.jsonl").read_text(encoding="utf-8").splitlines() if l.strip()]
    qs = [q["question"] for q in questions]
    (out / "bench_queries.txt").write_text(
        "# synthetic_v1 questions + distractor-domain queries (kairo-core bench)\n"
        + "\n".join(qs + ["travel policy reimbursement limit", "Plant 3 Expansion budget",
                          "ERP Migration risks", "Saffron Agro Exports invoice", "बजट पर चर्चा"]) + "\n",
        encoding="utf-8")
    total = sum(1 for p in docs.rglob("*") if p.is_file())
    manifest = {"name": out.name, "seed": seed, "documents": total, "eval_documents": base,
                "questions": len(questions), "by_extension": dict(sorted(kinds.items())),
                "based_on": "synthetic_v1"}
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2, ensure_ascii=False), encoding="utf-8")
    return manifest



def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=Path("eval/datasets/synthetic_scale5k"))
    ap.add_argument("--files", type=int, default=5000)
    ap.add_argument("--seed", type=int, default=7)
    a = ap.parse_args()
    m = build(a.out, a.files, a.seed)
    print(json.dumps(m, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
