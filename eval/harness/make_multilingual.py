#!/usr/bin/env python3
"""Write the multilingual evaluation set (Hindi / Gujarati / English / Hinglish).

30 short business documents (10 per language) and 60 queries. Each document has
one same-language paraphrase query and one cross-language (or Hinglish) query.
Queries deliberately avoid copying the document's words, so keyword search
can't solve them; this tests meaning-based (embedding) retrieval.

Output uses the same format as generate_corpus.py, so run_eval.py works on it.

Usage:
    python eval/harness/make_multilingual.py --out eval/datasets/multilingual_v1
"""

from __future__ import annotations

import argparse
import json
import shutil
from pathlib import Path

# (doc_id, lang, text, [(query, category), (query, category)])
DATA = [
    # ---------------- English documents ----------------
    ("en_01", "en", "The office will remain closed for Diwali, and all staff get two extra days off.",
     [("Is the office open during the festival holidays?", "same_en"),
      ("दिवाली पर दफ्तर बंद रहेगा क्या?", "cross")]),
    ("en_02", "en", "Under the new travel policy, AC 2-tier train fare is reimbursed for business trips longer than 500 km.",
     [("Which rail class can I claim for long work journeys?", "same_en"),
      ("lambi yatra ke liye train ka kaunsa class reimburse hota hai", "hinglish")]),
    ("en_03", "en", "The Bhiwandi warehouse has run out of cardboard boxes; the next shipment arrives on Monday.",
     [("When will packing cartons be restocked at the storage facility?", "same_en"),
      ("गोदाम में डिब्बे कब आएँगे?", "cross")]),
    ("en_04", "en", "IT is recalling Dell Latitude 5420 laptops because of swelling batteries.",
     [("Which notebooks are being taken back due to a power cell defect?", "same_en"),
      ("kaun se laptop ki battery phool rahi hai", "hinglish")]),
    ("en_05", "en", "The quarterly GST return must be filed by the 20th; the late fee is ₹50 per day.",
     [("What is the deadline and penalty for the tax filing?", "same_en"),
      ("जीएसटी रिटर्न देर से भरने पर कितना जुर्माना है?", "cross")]),
    ("en_06", "en", "From next month the canteen will start serving a millet-based breakfast.",
     [("What new morning meal will the cafeteria offer?", "same_en"),
      ("કેન્ટીનમાં નાસ્તામાં શું નવું મળશે?", "cross")]),
    ("en_07", "en", "Client Mehta Exports complained that payment for their last three invoices was delayed.",
     [("Which customer is unhappy about late settlement of bills?", "same_en"),
      ("किस ग्राहक ने भुगतान में देरी की शिकायत की?", "cross")]),
    ("en_08", "en", "The fire drill is scheduled for Thursday at 11 am; everyone should assemble in the parking lot.",
     [("When is the evacuation exercise and where do we gather?", "same_en"),
      ("ફાયર ડ્રિલ ક્યારે છે અને ક્યાં ભેગા થવાનું છે?", "cross")]),
    ("en_09", "en", "Interns will receive a stipend of ₹15,000 per month starting in June.",
     [("How much will trainees earn each month?", "same_en"),
      ("intern ko har mahine kitne paise milenge", "hinglish")]),
    ("en_10", "en", "The server room air conditioner failed overnight, so backups were moved to the cloud.",
     [("What happened to the cooling in the data center?", "same_en"),
      ("सर्वर रूम का एसी खराब होने पर बैकअप कहाँ भेजा गया?", "cross")]),
    # ---------------- Hindi documents ----------------
    ("hi_01", "hi", "कंपनी ने सभी कर्मचारियों के लिए स्वास्थ्य बीमा की राशि बढ़ाकर पाँच लाख रुपये कर दी है।",
     [("मेडिकल कवर अब कितने का है?", "same_hi"),
      ("What is the new medical insurance coverage for employees?", "cross")]),
    ("hi_02", "hi", "नए कार्यालय का उद्घाटन अगले महीने पुणे में होगा।",
     [("नया दफ्तर किस शहर में खुल रहा है?", "same_hi"),
      ("Where is the new branch opening?", "cross")]),
    ("hi_03", "hi", "बारिश के कारण ट्रक देर से पहुँचे, इसलिए डिलीवरी दो दिन टल गई।",
     [("माल पहुँचने में देरी क्यों हुई?", "same_hi"),
      ("Why was the shipment late?", "cross")]),
    ("hi_04", "hi", "वेतन इस बार महीने की पहली तारीख की बजाय पाँच तारीख को आएगा।",
     [("तनख्वाह किस दिन मिलेगी?", "same_hi"),
      ("On which date will salaries be paid this month?", "cross")]),
    ("hi_05", "hi", "ग्राहक ने उत्पाद की गुणवत्ता पर शिकायत की और पूरा माल वापस भेज दिया।",
     [("सामान लौटाने की वजह क्या थी?", "same_hi"),
      ("Why did the customer return the goods?", "cross")]),
    ("hi_06", "hi", "कर्मचारियों को हर शुक्रवार घर से काम करने की अनुमति दी गई है।",
     [("क्या हम सप्ताह में एक दिन घर से काम कर सकते हैं?", "same_hi"),
      ("kya friday ko work from home allowed hai", "hinglish")]),
    ("hi_07", "hi", "बिजली का बिल पिछले साल की तुलना में तीस प्रतिशत बढ़ गया है।",
     [("बिजली पर खर्च कितना ज़्यादा हुआ?", "same_hi"),
      ("How much has the power bill gone up compared to last year?", "cross")]),
    ("hi_08", "hi", "नई प्रिंटिंग मशीन खरीदने के लिए बोर्ड ने मंज़ूरी दे दी है।",
     [("निदेशकों ने कौन सी खरीद स्वीकृत की?", "same_hi"),
      ("Did the board approve buying new printing equipment?", "cross")]),
    ("hi_09", "hi", "सुरक्षा कारणों से पासवर्ड हर नब्बे दिन में बदलना ज़रूरी है।",
     [("लॉगिन का पासवर्ड कितने समय बाद बदलना होता है?", "same_hi"),
      ("How often must we reset our passwords?", "cross")]),
    ("hi_10", "hi", "वार्षिक खेल प्रतियोगिता में बिक्री टीम ने क्रिकेट का खिताब जीता।",
     [("क्रिकेट में कौन सी टीम विजेता बनी?", "same_hi"),
      ("ક્રિકેટ સ્પર્ધા કઈ ટીમે જીતી?", "cross")]),
    # ---------------- Gujarati documents ----------------
    ("gu_01", "gu", "કંપનીની વાર્ષિક સભા આવતા શનિવારે અમદાવાદમાં યોજાશે.",
     [("વાર્ષિક બેઠક ક્યાં અને ક્યારે છે?", "same_gu"),
      ("When is the annual general meeting?", "cross")]),
    ("gu_02", "gu", "કાચા માલના ભાવ વધતાં અમે ઉત્પાદનના ભાવમાં દસ ટકા વધારો કરીશું.",
     [("અમારી પ્રોડક્ટ મોંઘી કેમ થશે?", "same_gu"),
      ("उत्पाद की कीमतें क्यों बढ़ रही हैं?", "cross")]),
    ("gu_03", "gu", "નવા કર્મચારીઓ માટે તાલીમ કાર્યક્રમ સોમવારથી શરૂ થશે.",
     [("નવા સ્ટાફની ટ્રેનિંગ ક્યારથી છે?", "same_gu"),
      ("When does onboarding training for new hires begin?", "cross")]),
    ("gu_04", "gu", "ગોડાઉનમાં આગ લાગી હતી, પરંતુ કોઈને ઈજા થઈ નથી.",
     [("વેરહાઉસની દુર્ઘટનામાં કોઈ ઘાયલ થયું?", "same_gu"),
      ("Was anyone hurt in the warehouse fire?", "cross")]),
    ("gu_05", "gu", "ગ્રાહકો હવે યુપીઆઈ દ્વારા ચુકવણી કરી શકે છે.",
     [("શું ગ્રાહકો મોબાઇલથી પૈસા ભરી શકે?", "same_gu"),
      ("kya customer UPI se payment kar sakte hain", "hinglish")]),
    ("gu_06", "gu", "દિવાળી બોનસ આ વર્ષે એક મહિનાના પગાર જેટલું મળશે.",
     [("તહેવારનું બોનસ કેટલું છે?", "same_gu"),
      ("How much festival bonus will employees get this year?", "cross")]),
    ("gu_07", "gu", "ઓફિસનો સમય સવારે નવથી સાંજે છ વાગ્યા સુધીનો રહેશે.",
     [("કચેરી કેટલા વાગ્યે ખુલે અને બંધ થાય છે?", "same_gu"),
      ("What are the office working hours?", "cross")]),
    ("gu_08", "gu", "સૌર પેનલ લગાવવાથી વીજળીનો ખર્ચ અડધો થઈ ગયો.",
     [("સોલાર લગાવ્યા પછી લાઇટ બિલમાં શું ફરક પડ્યો?", "same_gu"),
      ("सोलर पैनल से बिजली का खर्च कितना कम हुआ?", "cross")]),
    ("gu_09", "gu", "નિકાસ ઓર્ડર માટે દુબઈના ગ્રાહક સાથે કરાર થયો.",
     [("વિદેશી ગ્રાહક સાથે કયો સોદો થયો?", "same_gu"),
      ("Did we sign an export deal with a client in Dubai?", "cross")]),
    ("gu_10", "gu", "કંપનીની વેબસાઇટ ગુજરાતી ભાષામાં પણ ઉપલબ્ધ છે.",
     [("વેબસાઇટ કઈ ભાષાઓમાં જોઈ શકાય?", "same_gu"),
      ("Is the company website available in Gujarati?", "cross")]),
]


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", type=Path, default=Path("eval/datasets/multilingual_v1"))
    args = ap.parse_args()
    if args.out.exists():
        shutil.rmtree(args.out)
    (args.out / "docs").mkdir(parents=True)
    questions = []
    for doc_id, lang, text, queries in DATA:
        rel = f"{lang}/{doc_id}.txt"
        path = args.out / "docs" / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text + "\n", encoding="utf-8")
        for q, cat in queries:
            questions.append({
                "id": f"m{len(questions) + 1:03d}", "type": "multilingual", "category": cat,
                "lang": "mixed" if cat in ("cross", "hinglish") else lang,
                "question": q, "answer": text, "source_groups": [[rel]],
            })
    with (args.out / "questions.jsonl").open("w", encoding="utf-8") as f:
        for q in questions:
            f.write(json.dumps(q, ensure_ascii=False) + "\n")
    print(f"Wrote {len(DATA)} documents and {len(questions)} questions to {args.out}")


if __name__ == "__main__":
    main()
