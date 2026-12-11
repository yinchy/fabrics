// Reads the fabric URL: ?key=value pairs and the page's view hash
// (#lat,lon,range,heading,tilt). Percent-encoding and + for space are accepted.

fn decode (text: &str) -> String
{
   let bytes = text.as_bytes ();
   let mut out: Vec<u8> = Vec::with_capacity (bytes.len ());
   let mut i = 0;

   while i < bytes.len ()
   {
      match bytes[i]
      {
         b'%' if i + 2 < bytes.len () && bytes[i + 1].is_ascii_hexdigit () && bytes[i + 2].is_ascii_hexdigit () =>
         {
            let hex = std::str::from_utf8 (&bytes[i + 1..i + 3]).unwrap_or ("00");
            out.push (u8::from_str_radix (hex, 16).unwrap_or (b'?'));
            i += 3;
         }
         b'+' => { out.push (b' '); i += 1; }
         c => { out.push (c); i += 1; }
      }
   }

   String::from_utf8_lossy (&out).into_owned ()
}

pub fn param (href: &str, key: &str) -> Option<String>
{
   let query = href.split ('#').next ()?.split_once ('?')?.1;

   query.split ('&')
      .map (|part| part.split_once ('=').unwrap_or ((part, "")))
      .find (|(k, _)| decode (k) == key)
      .map (|(_, v)| decode (v))
}

// Every number in the text, in order: "[40.7, -74]" -> [40.7, -74.0].
pub fn numbers (text: &str) -> Vec<f64>
{
   text.split (|c: char| matches! (c, '[' | ']' | '(' | ')' | ',' | ';') || c.is_whitespace ())
      .filter_map (|s| s.parse::<f64> ().ok ())
      .filter (|v| v.is_finite ())
      .collect ()
}

pub fn hash (href: &str) -> Option<String>
{
   href.split_once ('#').map (|(_, h)| decode (h)).filter (|h| !h.is_empty ())
}

#[cfg(test)]
mod tests
{
   use super::*;

   const BASE: &str = "https://cdn.rp1.com/fabric/open-earth.json";

   #[test]
   fn reads_params_and_the_hash ()
   {
      let url = format! ("{BASE}?q=Big%20Ben&layer=s2&lat_lon=[51.5,-0.12]#51.50070,-0.12460,2600,35.0,62.0");

      assert_eq! (param (&url, "q").as_deref (), Some ("Big Ben"));
      assert_eq! (param (&url, "layer").as_deref (), Some ("s2"));
      assert_eq! (numbers (&param (&url, "lat_lon").unwrap ()), vec![51.5, -0.12]);
      assert_eq! (numbers (&hash (&url).unwrap ()), vec![51.5007, -0.1246, 2600.0, 35.0, 62.0]);
   }

   #[test]
   fn missing_values_are_none ()
   {
      assert_eq! (param (BASE, "q"), None);
      assert_eq! (hash (BASE), None);
      assert_eq! (param (&format! ("{BASE}?q=a+b%2"), "q").as_deref (), Some ("a b%2"));
   }
}
