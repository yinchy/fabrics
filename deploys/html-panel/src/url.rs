#![allow(non_snake_case)]

// Resolves a page reference against the fabric's own URL, so Data.Page.sUrl can
// be relative to the fabric file. The host's REQUEST does not resolve anything.

fn Strip_Suffix (sUrl: &str) -> &str
{
   let nEnd = sUrl.find (['?', '#']).unwrap_or (sUrl.len ());

   &sUrl[..nEnd]
}

fn Split_Origin (sUrl: &str) -> (&str, &str)
{
   let Some (nScheme) = sUrl.find ("://") else { return ("", sUrl) };
   let nHost = nScheme + 3;
   let nPath = sUrl[nHost..].find ('/').map (|nIz| nHost + nIz).unwrap_or (sUrl.len ());

   (&sUrl[..nPath], &sUrl[nPath..])
}

fn Normalize (sPath: &str) -> String
{
   let mut aPart: Vec<&str> = Vec::new ();
   let bTrailing = sPath.ends_with ('/') || sPath.ends_with ("/.") || sPath.ends_with ("/..");

   for sPart in sPath.split ('/')
   {
      match sPart
      {
         "" | "." => {}
         ".." => { aPart.pop (); }
         _ => aPart.push (sPart),
      }
   }

   let mut sOut = String::from ("/");

   sOut.push_str (&aPart.join ("/"));

   if bTrailing && aPart.len () > 0
   {
      sOut.push ('/');
   }

   sOut
}

// True for a reference the panel can load: http(s), protocol-relative, or a path.
// False for fragments and other schemes (mailto:, javascript:, tel:, data:).
pub fn Is_Navigable (sHref: &str) -> bool
{
   let sHref = sHref.trim ();

   if sHref.is_empty () || sHref.starts_with ('#')
   {
      return false;
   }

   if let Some (nScheme) = sHref.find ("://")
   {
      let sScheme = &sHref[..nScheme];

      return sScheme.eq_ignore_ascii_case ("http") || sScheme.eq_ignore_ascii_case ("https");
   }

   match (sHref.find (':'), sHref.find (['/', '?', '#']))
   {
      (Some (nColon), Some (nStop)) => nColon > nStop,
      (Some (_), None) => false,
      _ => true,
   }
}

pub fn Without_Fragment (sUrl: &str) -> &str
{
   sUrl.split ('#').next ().unwrap_or (sUrl)
}

pub fn Resolve (sBase: &str, sRef: &str) -> String
{
   let sRef = sRef.trim ();

   if sRef.contains ("://")
   {
      return sRef.to_string ();
   }

   let sBase = Strip_Suffix (sBase.trim ());

   if let Some (sRest) = sRef.strip_prefix ("//")
   {
      let sScheme = sBase.find ("://").map (|nIz| &sBase[..nIz]).unwrap_or ("https");

      return format! ("{sScheme}://{sRest}");
   }

   let (sOrigin, sBasePath) = Split_Origin (sBase);

   let (sRefPath, sSuffix) = match sRef.find (['?', '#'])
   {
      Some (nIz) => (&sRef[..nIz], &sRef[nIz..]),
      None => (sRef, ""),
   };

   let sPath = if sRefPath.starts_with ('/')
   {
      sRefPath.to_string ()
   }
   else
   {
      let nSlash = sBasePath.rfind ('/').map (|nIz| nIz + 1).unwrap_or (0);

      format! ("{}{}", &sBasePath[..nSlash], sRefPath)
   };

   if sOrigin.is_empty ()
   {
      let sJoined = Normalize (&sPath);

      return if sPath.starts_with ('/') { sJoined + sSuffix } else { sJoined[1..].to_string () + sSuffix };
   }

   format! ("{}{}{}", sOrigin, Normalize (&sPath), sSuffix)
}

#[cfg(test)]
mod tests
{
   use super::{Is_Navigable, Resolve, Without_Fragment};

   #[test]
   fn Navigable ()
   {
      for sHref in ["a.html", "./a.html?x=1#top", "/a", "../a", "https://a/b", "HTTP://a/b", "//a/b", "dir/a:b.html", "?q=1", "a.html#frag"]
      {
         assert! (Is_Navigable (sHref), "{sHref}");
      }

      for sHref in ["", "  ", "#top", "mailto:a@b", "javascript:go()", "tel:123", "data:text/html,x", "ftp://a/b", "file:///a", "about:blank"]
      {
         assert! (!Is_Navigable (sHref), "{sHref}");
      }
   }

   #[test]
   fn Fragments ()
   {
      assert_eq! (Without_Fragment ("https://a/b.html#x"), "https://a/b.html");
      assert_eq! (Without_Fragment ("https://a/b.html?q=1"), "https://a/b.html?q=1");
   }

   #[test]
   fn Resolves ()
   {
      let sBase = "https://cdn.rp1.com/test/html-panel.json?v=2";

      assert_eq! (Resolve (sBase, "sample.html"), "https://cdn.rp1.com/test/sample.html");
      assert_eq! (Resolve (sBase, "./pages/a.html"), "https://cdn.rp1.com/test/pages/a.html");
      assert_eq! (Resolve (sBase, "../res/a.html?x=1"), "https://cdn.rp1.com/res/a.html?x=1");
      assert_eq! (Resolve (sBase, "/root.html"), "https://cdn.rp1.com/root.html");
      assert_eq! (Resolve (sBase, "//example.com/a.html"), "https://example.com/a.html");
      assert_eq! (Resolve (sBase, "http://example.com/a.html"), "http://example.com/a.html");
      assert_eq! (Resolve ("http://localhost:8787", "sample.html"), "http://localhost:8787/sample.html");
   }
}
