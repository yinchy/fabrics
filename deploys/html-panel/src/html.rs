#![allow(non_snake_case)]

// Static HTML to RmlUi RML.
//
// RmlUi (6.2 in Sneeze) parses a strict XHTML-like document and differs from a
// browser in ways a fetched page trips over:
//  - no user-agent stylesheet: every element is inline until CSS says otherwise,
//  - text decodes only &lt; &gt; &amp; &quot; &nbsp;,
//  - void tags must be self-closed and every other tag closed,
//  - no list markers,
//  - a font-family resolves only to faces the host loaded (Inter); any other
//    family draws no text at all.
// So the page is re-emitted as well-formed RML under BASE_RCSS, with scripts,
// embedded media, and form controls dropped. Links and buttons are kept: each gets
// an id and is returned as a TARGET, because the engine reports a panel click as
// the id of the nearest element at or above it.

use crate::url::Is_Navigable;

pub const BASE_RCSS: &str = "\
body { display: block; box-sizing: border-box; width: 100%; height: 100%; margin: 0; padding: 16dp; overflow: hidden; \
font-family: Inter; font-weight: normal; font-size: 16dp; line-height: 1.4; color: #1b1f24; background-color: #ffffff; }\n\
div, p, h1, h2, h3, h4, h5, h6, ul, ol, li, dl, dt, dd, blockquote, pre, figure, figcaption, section, article, \
header, footer, main, nav, aside, address, hr, fieldset, legend, details, summary, center, caption { display: block; }\n\
h1, h2, h3, h4, h5, h6 { font-weight: bold; }\n\
h1 { font-size: 2em; margin: 0.67em 0; }\n\
h2 { font-size: 1.5em; margin: 0.83em 0; }\n\
h3 { font-size: 1.17em; margin: 1em 0; }\n\
h4 { font-size: 1em; margin: 1.33em 0; }\n\
h5 { font-size: 0.83em; margin: 1.67em 0; }\n\
h6 { font-size: 0.67em; margin: 2.33em 0; }\n\
p, ul, ol, dl, blockquote, pre, figure, table { margin: 1em 0; }\n\
ul, ol { padding-left: 1.6em; }\n\
li { margin: 0.15em 0; }\n\
dd, blockquote { margin-left: 2em; }\n\
b, strong, th { font-weight: bold; }\n\
i, em, cite, var, dfn, address { font-style: italic; }\n\
u, ins { text-decoration: underline; }\n\
s, del, strike { text-decoration: line-through; }\n\
small { font-size: 0.83em; }\n\
big { font-size: 1.17em; }\n\
sub { font-size: 0.75em; vertical-align: sub; }\n\
sup { font-size: 0.75em; vertical-align: super; }\n\
a { color: #0b57d0; text-decoration: underline; }\n\
mark { background-color: #fff3a3; }\n\
pre { white-space: pre; }\n\
code, kbd, samp { background-color: #eef0f3; padding: 0 0.2em; }\n\
hr { height: 1dp; margin: 0.5em 0; background-color: #c8ccd2; border-width: 0; }\n\
center { text-align: center; }\n\
table { display: table; }\n\
thead, tbody, tfoot { display: table-row-group; }\n\
tr { display: table-row; }\n\
td, th { display: table-cell; padding: 0.25em 0.5em; text-align: left; }\n\
colgroup { display: table-column-group; }\n\
col { display: table-column; }\n\
img { display: inline-block; }\n\
.rml-button { display: inline-block; margin: 0.2em 0.4em 0.2em 0; padding: 0.4em 1em; font-weight: bold; \
text-align: center; color: #1b1f24; background-color: #e3e7ed; border-width: 1dp; border-color: #aab2be; border-radius: 6dp; }\n";

const VOID: &[&str] = &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];

const RAW: &[&str] = &["script", "style", "textarea", "title", "xmp"];

// Dropped together with everything inside them.
const DROP: &[&str] = &[
   "script", "noscript", "template", "iframe", "object", "embed", "svg", "math", "canvas", "video", "audio",
   "picture", "select", "textarea", "input", "title", "xmp", "style",
];

// Tag removed, content kept.
const UNWRAP: &[&str] = &["form", "label", "link", "meta", "base", "source", "track", "param", "wbr", "area", "map", "font"];

const CLOSES_P: &[&str] = &[
   "address", "article", "aside", "blockquote", "center", "details", "div", "dl", "fieldset", "figcaption", "figure",
   "footer", "h1", "h2", "h3", "h4", "h5", "h6", "header", "hr", "main", "nav", "ol", "p", "pre", "section", "table", "ul",
];

const P_SCOPE: &[&str] = &[
   "div", "li", "td", "th", "table", "blockquote", "section", "article", "main", "header", "footer", "nav", "aside",
   "ul", "ol", "dl", "figure", "center",
];

// Containers where whitespace-only text is noise (and upsets table layout).
const NO_TEXT: &[&str] = &["table", "thead", "tbody", "tfoot", "tr", "colgroup", "ul", "ol", "dl"];

const ENTITY: &[(&str, char)] = &[
   ("nbsp", '\u{a0}'), ("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("apos", '\''),
   ("copy", '©'), ("reg", '®'), ("trade", '™'), ("hellip", '…'), ("mdash", '—'), ("ndash", '–'),
   ("lsquo", '‘'), ("rsquo", '’'), ("sbquo", '‚'), ("ldquo", '“'), ("rdquo", '”'), ("bdquo", '„'),
   ("middot", '·'), ("bull", '•'), ("laquo", '«'), ("raquo", '»'), ("times", '×'), ("divide", '÷'),
   ("deg", '°'), ("plusmn", '±'), ("micro", 'µ'), ("para", '¶'), ("sect", '§'), ("euro", '€'),
   ("pound", '£'), ("yen", '¥'), ("cent", '¢'), ("larr", '←'), ("rarr", '→'), ("uarr", '↑'),
   ("darr", '↓'), ("harr", '↔'), ("frac12", '½'), ("frac14", '¼'), ("frac34", '¾'), ("sup2", '²'),
   ("sup3", '³'), ("iexcl", '¡'), ("iquest", '¿'), ("shy", '\u{ad}'), ("ensp", '\u{2002}'),
   ("emsp", '\u{2003}'), ("thinsp", '\u{2009}'), ("zwnj", '\u{200c}'), ("zwj", '\u{200d}'),
   ("aacute", 'á'), ("agrave", 'à'), ("acirc", 'â'), ("auml", 'ä'), ("atilde", 'ã'), ("aring", 'å'),
   ("eacute", 'é'), ("egrave", 'è'), ("ecirc", 'ê'), ("euml", 'ë'), ("iacute", 'í'), ("igrave", 'ì'),
   ("icirc", 'î'), ("iuml", 'ï'), ("oacute", 'ó'), ("ograve", 'ò'), ("ocirc", 'ô'), ("ouml", 'ö'),
   ("otilde", 'õ'), ("oslash", 'ø'), ("uacute", 'ú'), ("ugrave", 'ù'), ("ucirc", 'û'), ("uuml", 'ü'),
   ("ntilde", 'ñ'), ("ccedil", 'ç'), ("szlig", 'ß'), ("Aacute", 'Á'), ("Eacute", 'É'), ("Auml", 'Ä'),
   ("Ouml", 'Ö'), ("Uuml", 'Ü'), ("Ntilde", 'Ñ'), ("Ccedil", 'Ç'),
];

enum TOKEN<'a>
{
   Text (&'a str),
   Raw (&'a str),
   Open (String, Vec<(String, Option<String>)>, bool),
   Close (String),
}

fn Is_Name (c: u8) -> bool
{
   c.is_ascii_alphanumeric () || c == b'-' || c == b'_' || c == b':' || c == b'.'
}

fn Tokens (sHtml: &str) -> Vec<TOKEN<'_>>
{
   let aByte = sHtml.as_bytes ();
   let sLower = sHtml.to_ascii_lowercase ();
   let nLength = aByte.len ();
   let mut aToken = Vec::new ();
   let mut nIz = 0;

   let Next_Lt = |nFrom: usize| sHtml[nFrom..].find ('<').map (|n| nFrom + n).unwrap_or (nLength);
   let Find = |nFrom: usize, sNeedle: &str| sLower[nFrom..].find (sNeedle).map (|n| nFrom + n);

   while nIz < nLength
   {
      if aByte[nIz] != b'<'
      {
         let nEnd = Next_Lt (nIz);

         aToken.push (TOKEN::Text (&sHtml[nIz..nEnd]));
         nIz = nEnd;
         continue;
      }

      if sLower[nIz..].starts_with ("<!--")
      {
         nIz = Find (nIz + 4, "-->").map (|n| n + 3).unwrap_or (nLength);
         continue;
      }

      let nNext = aByte.get (nIz + 1).copied ().unwrap_or (0);

      if nNext == b'!' || nNext == b'?'
      {
         nIz = Find (nIz, ">").map (|n| n + 1).unwrap_or (nLength);
         continue;
      }

      if nNext == b'/'
      {
         let mut nEnd = nIz + 2;

         while nEnd < nLength && Is_Name (aByte[nEnd])
         {
            nEnd += 1;
         }

         let sName = sLower[nIz + 2..nEnd].to_string ();

         nIz = Find (nEnd, ">").map (|n| n + 1).unwrap_or (nLength);

         if !sName.is_empty ()
         {
            aToken.push (TOKEN::Close (sName));
         }
         continue;
      }

      if !nNext.is_ascii_alphabetic ()
      {
         let nEnd = Next_Lt (nIz + 1);

         aToken.push (TOKEN::Text (&sHtml[nIz..nEnd]));
         nIz = nEnd;
         continue;
      }

      let mut nAt = nIz + 1;

      while nAt < nLength && Is_Name (aByte[nAt])
      {
         nAt += 1;
      }

      let sName = sLower[nIz + 1..nAt].to_string ();
      let mut aAttr = Vec::new ();
      let mut bSelf = false;

      loop
      {
         while nAt < nLength && aByte[nAt].is_ascii_whitespace ()
         {
            nAt += 1;
         }

         if nAt >= nLength
         {
            break;
         }

         if aByte[nAt] == b'>'
         {
            nAt += 1;
            break;
         }

         if aByte[nAt] == b'/'
         {
            bSelf = aByte.get (nAt + 1) == Some (&b'>');
            nAt += 1;
            continue;
         }

         let nName = nAt;

         while nAt < nLength && !aByte[nAt].is_ascii_whitespace () && !matches! (aByte[nAt], b'=' | b'>' | b'/')
         {
            nAt += 1;
         }

         let sAttr = sLower[nName..nAt].to_string ();

         while nAt < nLength && aByte[nAt].is_ascii_whitespace ()
         {
            nAt += 1;
         }

         let mut sValue = None;

         if nAt < nLength && aByte[nAt] == b'='
         {
            nAt += 1;

            while nAt < nLength && aByte[nAt].is_ascii_whitespace ()
            {
               nAt += 1;
            }

            if nAt < nLength && (aByte[nAt] == b'"' || aByte[nAt] == b'\'')
            {
               let cQuote = aByte[nAt] as char;
               let nStart = nAt + 1;
               let nEnd = sHtml[nStart..].find (cQuote).map (|n| nStart + n).unwrap_or (nLength);

               sValue = Some (sHtml[nStart..nEnd].to_string ());
               nAt = (nEnd + 1).min (nLength);
            }
            else
            {
               let nStart = nAt;

               while nAt < nLength && !aByte[nAt].is_ascii_whitespace () && aByte[nAt] != b'>'
               {
                  nAt += 1;
               }

               sValue = Some (sHtml[nStart..nAt].to_string ());
            }
         }

         if nAt == nName
         {
            nAt += 1;
            continue;
         }

         aAttr.push ((sAttr, sValue));
      }

      nIz = nAt;

      if RAW.contains (&sName.as_str ()) && !bSelf
      {
         let sClose = format! ("</{sName}");
         let nEnd = Find (nIz, &sClose).unwrap_or (nLength);

         aToken.push (TOKEN::Open (sName.clone (), aAttr, false));
         aToken.push (TOKEN::Raw (&sHtml[nIz..nEnd]));
         aToken.push (TOKEN::Close (sName));
         nIz = Find (nEnd, ">").map (|n| n + 1).unwrap_or (nLength);
         continue;
      }

      aToken.push (TOKEN::Open (sName, aAttr, bSelf));
   }

   aToken
}

pub fn Decode (sText: &str) -> String
{
   let mut sOut = String::with_capacity (sText.len ());
   let mut sRest = sText;

   while let Some (nAmp) = sRest.find ('&')
   {
      sOut.push_str (&sRest[..nAmp]);
      sRest = &sRest[nAmp..];

      let nSemi = sRest[1..].find (';').map (|n| n + 1).filter (|&n| n <= 33);
      let cChar = nSemi.and_then (|nSemi|
      {
         let sName = &sRest[1..nSemi];

         if let Some (sNumber) = sName.strip_prefix ('#')
         {
            let nCode = match sNumber.strip_prefix (['x', 'X'])
            {
               Some (sHex) => u32::from_str_radix (sHex, 16).ok (),
               None => sNumber.parse::<u32> ().ok (),
            };

            nCode.and_then (char::from_u32)
         }
         else
         {
            ENTITY.iter ().find (|(sKey, _)| *sKey == sName).map (|(_, c)| *c)
         }
      });

      match (cChar, nSemi)
      {
         (Some (c), Some (nSemi)) =>
         {
            sOut.push (c);
            sRest = &sRest[nSemi + 1..];
         }
         _ =>
         {
            sOut.push ('&');
            sRest = &sRest[1..];
         }
      }
   }

   sOut.push_str (sRest);
   sOut
}

pub fn Escape (sText: &str) -> String
{
   let mut sOut = String::with_capacity (sText.len ());

   for c in sText.chars ()
   {
      match c
      {
         '&' => sOut.push_str ("&amp;"),
         '<' => sOut.push_str ("&lt;"),
         '>' => sOut.push_str ("&gt;"),
         '\u{a0}' => sOut.push_str ("&nbsp;"),
         _ => sOut.push (c),
      }
   }

   sOut
}

fn Font_Shorthand (sValue: &str) -> String
{
   let sValue = sValue.trim ().trim_end_matches ("!important").trim ();
   let aWord: Vec<&str> = sValue.split_whitespace ().collect ();
   // A bare number is a weight; the size carries a unit (or a /line-height).
   let nSize = aWord.iter ().position (|sWord|
   {
      let sSize = sWord.split ('/').next ().unwrap_or ("");
      let sUnit = sSize.trim_start_matches (|c: char| c.is_ascii_digit () || c == '.');

      sSize.len () > sUnit.len () && (!sUnit.is_empty () || sWord.contains ('/'))
   });

   let Some (nSize) = nSize else { return "font-family: Inter".to_string () };

   let (sSize, sLine) = match aWord[nSize].split_once ('/')
   {
      Some ((sSize, sLine)) => (sSize, Some (sLine)),
      None => (aWord[nSize], None),
   };

   let mut sOut = String::from ("font: ");

   for sWord in &aWord[..nSize]
   {
      sOut.push_str (sWord);
      sOut.push (' ');
   }

   sOut.push_str (sSize);
   sOut.push_str (" Inter");

   if let Some (sLine) = sLine.filter (|s| !s.is_empty ())
   {
      sOut.push_str ("; line-height: ");
      sOut.push_str (sLine);
   }

   sOut
}

// Points every font-family (and font shorthand) at Inter. Works on a whole
// stylesheet and on a style attribute.
pub fn Rewrite_Fonts (sCss: &str) -> String
{
   let aByte = sCss.as_bytes ();
   let mut sOut = String::with_capacity (sCss.len ());
   let mut nIz = 0;
   let mut bStart = true;

   while nIz < aByte.len ()
   {
      if bStart && aByte[nIz].is_ascii_alphabetic ()
      {
         let mut nEnd = nIz;

         while nEnd < aByte.len () && (aByte[nEnd].is_ascii_alphanumeric () || aByte[nEnd] == b'-')
         {
            nEnd += 1;
         }

         let sName = sCss[nIz..nEnd].to_ascii_lowercase ();
         let mut nColon = nEnd;

         while nColon < aByte.len () && aByte[nColon].is_ascii_whitespace ()
         {
            nColon += 1;
         }

         if (sName == "font-family" || sName == "font") && aByte.get (nColon) == Some (&b':')
         {
            let nValue = nColon + 1;
            let nStop = sCss[nValue..].find ([';', '}']).map (|n| nValue + n).unwrap_or (aByte.len ());
            let sValue = &sCss[nValue..nStop];

            if sName == "font-family"
            {
               sOut.push_str ("font-family: Inter");
            }
            else
            {
               sOut.push_str (&Font_Shorthand (sValue));
            }

            sOut.push_str (&sValue[sValue.trim_end ().len ()..]);
            nIz = nStop;
            bStart = false;
            continue;
         }

         sOut.push_str (&sCss[nIz..nEnd]);
         nIz = nEnd;
         bStart = false;
         continue;
      }

      let c = aByte[nIz];

      if c == b'{' || c == b';' || c == b'}'
      {
         bStart = true;
      }
      else if !c.is_ascii_whitespace ()
      {
         bStart = false;
      }

      let nNext = nIz + sCss[nIz..].chars ().next ().map (|c| c.len_utf8 ()).unwrap_or (1);

      sOut.push_str (&sCss[nIz..nNext]);
      nIz = nNext;
   }

   sOut
}

fn Skip_Block (sCss: &str, nFrom: usize) -> usize
{
   let mut nDepth = 0;

   for (nIz, c) in sCss[nFrom..].char_indices ()
   {
      match c
      {
         '{' => nDepth += 1,
         '}' =>
         {
            nDepth -= 1;

            if nDepth <= 0
            {
               return nFrom + nIz + 1;
            }
         }
         ';' if nDepth == 0 => return nFrom + nIz + 1,
         _ => {}
      }
   }

   sCss.len ()
}

// Comments and the at-rules RCSS does not take (@import would also need a fetch).
pub fn Clean_Css (sCss: &str) -> String
{
   let mut sNoComment = String::with_capacity (sCss.len ());
   let mut sRest = sCss;

   while let Some (nStart) = sRest.find ("/*")
   {
      sNoComment.push_str (&sRest[..nStart]);
      sRest = sRest[nStart + 2..].find ("*/").map (|n| &sRest[nStart + 2 + n + 2..]).unwrap_or ("");
   }

   sNoComment.push_str (sRest);

   let mut sOut = String::with_capacity (sNoComment.len ());
   let mut nIz = 0;

   while let Some (nAt) = sNoComment[nIz..].find ('@').map (|n| nIz + n)
   {
      sOut.push_str (&sNoComment[nIz..nAt]);

      let nName = sNoComment[nAt + 1..].find (|c: char| !(c.is_ascii_alphanumeric () || c == '-')).map (|n| nAt + 1 + n).unwrap_or (sNoComment.len ());
      let sRule = sNoComment[nAt + 1..nName].to_ascii_lowercase ();

      if matches! (sRule.as_str (), "media" | "keyframes" | "spritesheet" | "decorator")
      {
         sOut.push ('@');
         nIz = nAt + 1;
      }
      else
      {
         nIz = Skip_Block (&sNoComment, nAt);
      }
   }

   sOut.push_str (&sNoComment[nIz..]);
   Rewrite_Fonts (&sOut)
}

// A link or button the panel can act on when it is clicked. The engine reports a
// click as the id of the nearest element at or above it that has one.
pub struct TARGET
{
   pub sId: String,
   pub sHref: String,
   pub sAction: String,
}

pub struct CONVERTED
{
   pub sRml: String,
   pub aTarget: Vec<TARGET>,
}

fn Attribute<'a> (aAttr: &'a [(String, Option<String>)], sName: &str) -> Option<&'a str>
{
   aAttr.iter ().find (|(sKey, _)| sKey == sName).map (|(_, sValue)| sValue.as_deref ().unwrap_or (""))
}

fn Attributes (aAttr: &[(String, Option<String>)], aSkip: &[&str]) -> String
{
   let mut sOut = String::new ();

   for (sName, sValue) in aAttr
   {
      if sName.is_empty () || sName.starts_with ("on") || !sName.bytes ().all (Is_Name) || aSkip.contains (&sName.as_str ())
      {
         continue;
      }

      let mut sValue = match sValue
      {
         Some (sValue) => Decode (sValue),
         None => sName.clone (),
      };

      if sName == "style"
      {
         sValue = Rewrite_Fonts (&sValue);
      }

      let cQuote = if !sValue.contains ('"') { '"' } else if !sValue.contains ('\'') { '\'' } else { sValue = sValue.replace ('"', "'"); '"' };

      sOut.push (' ');
      sOut.push_str (sName);
      sOut.push ('=');
      sOut.push (cQuote);
      sOut.push_str (&sValue);
      sOut.push (cQuote);
   }

   sOut
}

struct OPEN
{
   sName: String,
   sSource: String,
   nCount: i64,
}

struct BUILDER
{
   sOut: String,
   aStack: Vec<OPEN>,
   aTarget: Vec<TARGET>,
   nId: u32,
}

impl BUILDER
{
   // The page's own id when it is safe to write back unquoted, else a fresh one.
   fn Id (&mut self, aAttr: &[(String, Option<String>)], sPrefix: &str) -> String
   {
      if let Some (sId) = Attribute (aAttr, "id")
      {
         let sId = Decode (sId);

         if !sId.is_empty () && sId.bytes ().all (|c| c.is_ascii_alphanumeric () || c == b'-' || c == b'_')
         {
            return sId;
         }
      }

      self.nId += 1;
      format! ("{sPrefix}{}", self.nId)
   }

   fn Target (&mut self, sId: &str, aAttr: &[(String, Option<String>)], sHref: &str)
   {
      let sAction = Attribute (aAttr, "data-action").map (|sValue| Decode (sValue).trim ().to_string ()).unwrap_or_default ();
      let sHref = if sHref.is_empty () { Attribute (aAttr, "data-href").map (|sValue| Decode (sValue).trim ().to_string ()).unwrap_or_default () } else { sHref.to_string () };

      if (!sAction.is_empty () || Is_Navigable (&sHref)) && !self.aTarget.iter ().any (|pTarget| pTarget.sId == sId)
      {
         self.aTarget.push (TARGET { sId: sId.to_string (), sHref: if Is_Navigable (&sHref) { sHref } else { String::new () }, sAction });
      }
   }

   // <button> and <input type=button|submit|reset> become a styled block the user can click.
   fn Button_Attributes (&mut self, aAttr: &[(String, Option<String>)]) -> String
   {
      let sId = self.Id (aAttr, "hp-b");
      let sClass = Attribute (aAttr, "class").map (|sClass| format! (" {}", Decode (sClass).replace ('"', ""))).unwrap_or_default ();

      self.Target (&sId, aAttr, "");

      format! (" class=\"rml-button{sClass}\" id=\"{sId}\"{}", Attributes (aAttr, &["id", "class", "type", "name", "value", "disabled", "data-href", "data-action"]))
   }

   fn Input_Button (&mut self, aAttr: &[(String, Option<String>)])
   {
      let sType = Attribute (aAttr, "type").unwrap_or ("").to_ascii_lowercase ();
      let sDefault = match sType.as_str () { "submit" => "Submit", "reset" => "Reset", _ => "" };
      let sLabel = Attribute (aAttr, "value").map (Decode).filter (|sValue| !sValue.is_empty ()).unwrap_or_else (|| sDefault.to_string ());
      let sAttr = self.Button_Attributes (aAttr);

      self.sOut.push_str (&format! ("<div{sAttr}>{}</div>", Escape (&sLabel)));
   }

   fn Pop_To (&mut self, nKeep: usize)
   {
      while self.aStack.len () > nKeep
      {
         let pOpen = self.aStack.pop ().unwrap ();

         self.sOut.push_str ("</");
         self.sOut.push_str (&pOpen.sName);
         self.sOut.push ('>');
      }
   }

   // Closes the outermost open target above the nearest boundary.
   fn Close_Implied (&mut self, aTarget: &[&str], aBoundary: &[&str])
   {
      let mut nClose = None;

      for nIz in (0..self.aStack.len ()).rev ()
      {
         let sName = self.aStack[nIz].sName.as_str ();

         if aBoundary.contains (&sName)
         {
            break;
         }

         if aTarget.contains (&sName)
         {
            nClose = Some (nIz);
         }
      }

      if let Some (nIz) = nClose
      {
         self.Pop_To (nIz);
      }
   }

   fn Open (&mut self, sName: &str, aAttr: &[(String, Option<String>)], bSelf: bool)
   {
      if CLOSES_P.contains (&sName)
      {
         self.Close_Implied (&["p"], P_SCOPE);
      }

      match sName
      {
         "li" => self.Close_Implied (&["li"], &["ul", "ol"]),
         "dt" | "dd" => self.Close_Implied (&["dt", "dd"], &["dl"]),
         "tr" => self.Close_Implied (&["td", "th", "tr"], &["table", "thead", "tbody", "tfoot"]),
         "td" | "th" => self.Close_Implied (&["td", "th"], &["tr", "table"]),
         "thead" | "tbody" | "tfoot" => self.Close_Implied (&["td", "th", "tr", "thead", "tbody", "tfoot"], &["table"]),
         _ => {}
      }

      let (sTag, sAttr) = match sName
      {
         "button" => ("div", self.Button_Attributes (aAttr)),

         "a" => match Attribute (aAttr, "href").map (Decode).filter (|sHref| Is_Navigable (sHref))
         {
            Some (sHref) =>
            {
               let sId = self.Id (aAttr, "hp-l");

               self.Target (&sId, aAttr, &sHref);
               ("a", format! (" id=\"{sId}\"{}", Attributes (aAttr, &["id"])))
            }
            None => ("a", Attributes (aAttr, &[])),
         },

         _ => (sName, Attributes (aAttr, &[])),
      };

      if VOID.contains (&sName)
      {
         self.sOut.push_str (&format! ("<{sTag}{sAttr}/>"));
         return;
      }

      if bSelf
      {
         self.sOut.push_str (&format! ("<{sTag}{sAttr}></{sTag}>"));
         return;
      }

      let nStart = if sName == "ol"
      {
         aAttr.iter ().find (|(sKey, _)| sKey == "start").and_then (|(_, sValue)| sValue.as_ref ()?.trim ().parse::<i64> ().ok ()).unwrap_or (1) - 1
      }
      else
      {
         0
      };

      self.sOut.push_str (&format! ("<{sTag}{sAttr}>"));
      self.aStack.push (OPEN { sName: sTag.to_string (), sSource: sName.to_string (), nCount: nStart });

      if sName == "li"
      {
         let nLen = self.aStack.len ();
         let pList = self.aStack[..nLen - 1].iter_mut ().rev ().find (|pOpen| pOpen.sName == "ul" || pOpen.sName == "ol");

         if let Some (pList) = pList
         {
            let sMarker = if pList.sName == "ol"
            {
               pList.nCount += 1;
               format! ("{}.", pList.nCount)
            }
            else
            {
               "\u{2022}".to_string ()
            };

            self.sOut.push_str (&format! ("<span class=\"rml-marker\">{sMarker}&nbsp;</span>"));
         }
      }
   }

   fn Close (&mut self, sName: &str)
   {
      if let Some (nIz) = self.aStack.iter ().rposition (|pOpen| pOpen.sSource == sName)
      {
         self.Pop_To (nIz);
      }
   }

   fn Text (&mut self, sText: &str)
   {
      if sText.trim ().is_empty ()
      {
         if self.aStack.last ().is_some_and (|pOpen| NO_TEXT.contains (&pOpen.sName.as_str ()))
         {
            return;
         }
      }

      self.sOut.push_str (&Escape (&Decode (sText)));
   }
}

pub fn Html_To_Rml (sHtml: &str, sCss: &str) -> String
{
   Convert (sHtml, sCss).sRml
}

// sCss is extra RCSS appended after the page's own styles.
pub fn Convert (sHtml: &str, sCss: &str) -> CONVERTED
{
   let mut aStyle: Vec<&str> = Vec::new ();
   let mut sBody = String::new ();
   let mut pBuilder = BUILDER { sOut: String::new (), aStack: Vec::new (), aTarget: Vec::new (), nId: 0 };
   let mut nHead = 0;
   let mut pSkip: Option<(String, u32)> = None;
   let mut sRaw = String::new ();
   let sHtml = sHtml.trim_start_matches ('\u{feff}');

   for pToken in Tokens (sHtml)
   {
      if let Some ((sSkip, nDepth)) = &mut pSkip
      {
         match &pToken
         {
            TOKEN::Open (sName, _, bSelf) if sName == sSkip && !*bSelf => *nDepth += 1,
            TOKEN::Close (sName) if sName == sSkip =>
            {
               *nDepth -= 1;

               if *nDepth == 0
               {
                  pSkip = None;
               }
            }
            _ => {}
         }
         continue;
      }

      match pToken
      {
         TOKEN::Raw (sText) =>
         {
            if sRaw == "style"
            {
               aStyle.push (sText);
            }
         }

         TOKEN::Open (sName, aAttr, bSelf) =>
         {
            if RAW.contains (&sName.as_str ())
            {
               sRaw = sName;
               continue;
            }

            match sName.as_str ()
            {
               "html" => continue,
               "head" => { nHead += 1; continue; }
               "body" =>
               {
                  sBody = Attributes (&aAttr, &[]);
                  nHead = 0;
                  continue;
               }
               _ => {}
            }

            if nHead > 0 || UNWRAP.contains (&sName.as_str ()) || sName.contains (':')
            {
               continue;
            }

            if sName == "input"
            {
               if matches! (Attribute (&aAttr, "type").map (|sType| sType.to_ascii_lowercase ()).as_deref (), Some ("button" | "submit" | "reset"))
               {
                  pBuilder.Input_Button (&aAttr);
               }
               continue;
            }

            if DROP.contains (&sName.as_str ())
            {
               if !bSelf && !VOID.contains (&sName.as_str ())
               {
                  pSkip = Some ((sName, 1));
               }
               continue;
            }

            pBuilder.Open (&sName, &aAttr, bSelf);
         }

         TOKEN::Close (sName) =>
         {
            if RAW.contains (&sName.as_str ())
            {
               sRaw.clear ();
               continue;
            }

            match sName.as_str ()
            {
               "html" | "body" => continue,
               "head" => { nHead = if nHead > 0 { nHead - 1 } else { 0 }; continue; }
               _ => {}
            }

            if nHead > 0 || UNWRAP.contains (&sName.as_str ()) || DROP.contains (&sName.as_str ()) || sName.contains (':')
            {
               continue;
            }

            pBuilder.Close (&sName);
         }

         TOKEN::Text (sText) =>
         {
            if nHead == 0
            {
               pBuilder.Text (sText);
            }
         }
      }
   }

   pBuilder.Pop_To (0);

   let mut sStyle = String::from (BASE_RCSS);

   for sPage in aStyle
   {
      sStyle.push_str (&Clean_Css (sPage));
      sStyle.push ('\n');
   }

   if !sCss.trim ().is_empty ()
   {
      sStyle.push_str (&Clean_Css (sCss));
      sStyle.push ('\n');
   }

   let sRml = format! ("<rml><head><style>{}</style></head><body{}>{}</body></rml>", sStyle, sBody, pBuilder.sOut);

   CONVERTED { sRml, aTarget: pBuilder.aTarget }
}

// A plain status card (loading, errors) on the same base sheet.
pub fn Message_Rml (sTitle: &str, sDetail: &str) -> String
{
   Message_Buttons_Rml (sTitle, sDetail, &[])
}

// The same card with clickable buttons, each (id, label), under the detail text.
pub fn Message_Buttons_Rml (sTitle: &str, sDetail: &str, aButton: &[(&str, &str)]) -> String
{
   let mut sButton = String::new ();

   for (sId, sLabel) in aButton
   {
      sButton.push_str (&format! ("<div class=\"rml-button\" id=\"{sId}\">{}</div>", Escape (sLabel)));
   }

   format! (
      "<rml><head><style>{BASE_RCSS}\
#msg {{ display: block; position: absolute; left: 8%; top: 30%; width: 84%; text-align: center; }}\
#title {{ display: block; font-size: 28dp; font-weight: bold; margin: 0 0 12dp 0; }}\
#detail {{ display: block; font-size: 16dp; color: #5b6470; margin: 0 0 16dp 0; }}\
</style></head><body><div id=\"msg\"><span id=\"title\">{}</span><span id=\"detail\">{}</span>{sButton}</div></body></rml>",
      Escape (sTitle),
      Escape (sDetail).replace ('\n', "<br/>"),
   )
}

#[cfg(test)]
mod tests
{
   use super::*;

   fn Body (sRml: &str) -> &str
   {
      let nStart = sRml.find ("<body").unwrap ();
      let nOpen = sRml[nStart..].find ('>').unwrap () + nStart + 1;
      let nEnd = sRml.rfind ("</body>").unwrap ();

      &sRml[nOpen..nEnd]
   }

   #[test]
   fn Closes_Void_And_Implied ()
   {
      let sRml = Html_To_Rml ("<p>one<br>two<p>three<img src=a.png><ul><li>a<li>b</ul>", "");

      assert_eq! (
         Body (&sRml),
         "<p>one<br/>two</p><p>three<img src=\"a.png\"/></p><ul><li><span class=\"rml-marker\">\u{2022}&nbsp;</span>a</li><li><span class=\"rml-marker\">\u{2022}&nbsp;</span>b</li></ul>"
      );
   }

   #[test]
   fn Numbers_Ordered_Lists ()
   {
      let sRml = Html_To_Rml ("<ol start=\"3\"><li>a</li><li>b</li></ol>", "");

      assert! (Body (&sRml).contains (">3.&nbsp;</span>a"));
      assert! (Body (&sRml).contains (">4.&nbsp;</span>b"));
   }

   #[test]
   fn Drops_Head_Scripts_And_Handlers ()
   {
      let sHtml = "<!DOCTYPE html><html><head><title>T</title><meta charset=utf-8><script>if (a < b) {}</script>\
                   <style>p { font-family: Arial, sans-serif; color: red } /* c */ @import url(x.css);</style></head>\
                   <body class=\"page\" onload=\"x()\"><!-- note --><p onclick=\"y()\">Hi</p><svg><g><text>no</text></g></svg><script>z()</script></body></html>";
      let sRml = Html_To_Rml (sHtml, "");

      assert_eq! (Body (&sRml), "<p>Hi</p>");
      assert! (sRml.contains ("<body class=\"page\">"));
      assert! (sRml.contains ("p { font-family: Inter; color: red }"));
      assert! (!sRml.contains ("@import"));
      assert! (!sRml.contains ("<title>"));
   }

   #[test]
   fn Decodes_Entities ()
   {
      let sRml = Html_To_Rml ("<p>A &amp; B &mdash; &copy; &#169; &#x2014; &nbsp;x &lt;tag&gt; &bogus; & done</p>", "");

      assert_eq! (Body (&sRml), "<p>A &amp; B — © © — &nbsp;x &lt;tag&gt; &amp;bogus; &amp; done</p>");
   }

   #[test]
   fn Rewrites_Fonts ()
   {
      assert_eq! (Rewrite_Fonts ("color: red; font-family: 'Helvetica Neue', Arial"), "color: red; font-family: Inter");
      assert_eq! (Rewrite_Fonts ("h1{font: bold 24px/1.2 Georgia, serif}"), "h1{font: bold 24px Inter; line-height: 1.2}");
      assert_eq! (Rewrite_Fonts ("p { font: menu; }"), "p { font-family: Inter; }");
      assert_eq! (Rewrite_Fonts (".a{font:italic 600 14px/20px \"Segoe UI\",sans-serif}"), ".a{font: italic 600 14px Inter; line-height: 20px}");
      assert_eq! (Rewrite_Fonts ("b{font: 700 1.2em Arial}"), "b{font: 700 1.2em Inter}");
      assert_eq! (Rewrite_Fonts ("p { font-size: 12px; font-weight: 600 }"), "p { font-size: 12px; font-weight: 600 }");
      assert_eq! (Rewrite_Fonts ("@media (max-width: 600px) { p { font-family: x } }"), "@media (max-width: 600px) { p { font-family: Inter } }");
   }

   #[test]
   fn Fixes_Tables ()
   {
      let sRml = Html_To_Rml ("<table>\n<tr><th>a<th>b\n<tr><td>1<td>2\n</table>", "");

      assert_eq! (Body (&sRml), "<table><tr><th>a</th><th>b\n</th></tr><tr><td>1</td><td>2\n</td></tr></table>");
   }

   #[test]
   fn Nests_Lists_And_Row_Groups ()
   {
      let sList = Html_To_Rml ("<ul><li>a<ul><li>b</ul><li>c</ul>", "");

      assert_eq! (Body (&sList).matches ("<li>").count (), 3);
      assert! (Body (&sList).ends_with ("b</li></ul></li><li><span class=\"rml-marker\">\u{2022}&nbsp;</span>c</li></ul>"));

      let sTable = Html_To_Rml ("<table><thead><tr><th>h<tbody><tr><td>1</table>", "");

      assert_eq! (Body (&sTable), "<table><thead><tr><th>h</th></tr></thead><tbody><tr><td>1</td></tr></tbody></table>");
   }

   #[test]
   fn Keeps_Media_And_Drops_Font_Face ()
   {
      let sCss = Clean_Css ("@font-face { font-family: X; src: url(x.woff) } @media (min-width: 1px) { a { color: red } } b { color: blue }");

      assert! (!sCss.contains ("font-face"));
      assert! (sCss.contains ("@media (min-width: 1px) { a { color: red } }"));
      assert! (sCss.contains ("b { color: blue }"));
   }

   #[test]
   fn Ignores_Stray_Closers_And_Closes_At_End ()
   {
      let sRml = Html_To_Rml ("</div><div><span>open", "");

      assert_eq! (Body (&sRml), "<div><span>open</span></div>");
   }

   #[test]
   fn Links_Get_Ids_And_Targets ()
   {
      let pDone = Convert ("<p><a href=\"next.html\">Next</a> <a href=\"#top\">Top</a> <a href=\"mailto:a@b\">Mail</a> <a id=\"mine\" href=\"https://x/y\">Y</a> <a>No href</a></p>", "");

      assert_eq! (
         Body (&pDone.sRml),
         "<p><a id=\"hp-l1\" href=\"next.html\">Next</a> <a href=\"#top\">Top</a> <a href=\"mailto:a@b\">Mail</a> <a id=\"mine\" href=\"https://x/y\">Y</a> <a>No href</a></p>"
      );

      let aPair: Vec<(&str, &str)> = pDone.aTarget.iter ().map (|pTarget| (pTarget.sId.as_str (), pTarget.sHref.as_str ())).collect ();

      assert_eq! (aPair, vec![("hp-l1", "next.html"), ("mine", "https://x/y")]);
   }

   #[test]
   fn Buttons_Become_Clickable_Blocks ()
   {
      let pDone = Convert (
         "<form><button data-href=\"p2.html\" class=\"big\">Next <b>page</b></button> \
          <input type=\"button\" id=\"go\" value=\"Go &amp; see\" data-action=\"reload\"> \
          <input type=submit> <input type=text name=q> <button id=\"x y\" data-action=\"back\">Back</button></form>",
         "",
      );

      assert_eq! (
         Body (&pDone.sRml),
         "<div class=\"rml-button big\" id=\"hp-b1\">Next <b>page</b></div> \
          <div class=\"rml-button\" id=\"go\">Go &amp; see</div> \
          <div class=\"rml-button\" id=\"hp-b2\">Submit</div>  \
          <div class=\"rml-button\" id=\"hp-b3\">Back</div>"
      );

      let aTarget: Vec<(&str, &str, &str)> = pDone.aTarget.iter ().map (|pTarget| (pTarget.sId.as_str (), pTarget.sHref.as_str (), pTarget.sAction.as_str ())).collect ();

      assert_eq! (aTarget, vec![("hp-b1", "p2.html", ""), ("go", "", "reload"), ("hp-b3", "", "back")]);
   }

   #[test]
   fn Button_Card_Has_Ids ()
   {
      let sRml = Message_Buttons_Rml ("Oops", "404", &[("hp-back", "Back"), ("hp-reload", "Reload")]);

      assert! (sRml.contains ("<div class=\"rml-button\" id=\"hp-back\">Back</div><div class=\"rml-button\" id=\"hp-reload\">Reload</div>"));
   }

   #[test]
   fn Strips_Byte_Order_Mark ()
   {
      assert_eq! (Body (&Html_To_Rml ("\u{feff}<p>x</p>", "")), "<p>x</p>");
   }

   #[test]
   fn Message_Escapes ()
   {
      let sRml = Message_Rml ("Not <found>", "404\nhttps://a/b?x=1&y=2");

      assert! (sRml.contains ("Not &lt;found&gt;"));
      assert! (sRml.contains ("404<br/>https://a/b?x=1&amp;y=2"));
   }
}
