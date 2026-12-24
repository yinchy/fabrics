// Prints the RML that html_panel.wasm would hand the panel for an HTML file.
//    cargo run --example convert --target x86_64-pc-windows-msvc -- sample.html [extra.rcss]

#![allow(non_snake_case)]

fn main ()
{
   let aArg: Vec<String> = std::env::args ().skip (1).collect ();
   let Some (sPath) = aArg.first () else
   {
      eprintln! ("usage: convert <page.html> [extra.rcss]");
      std::process::exit (2);
   };

   let aHtml = std::fs::read (sPath).expect ("read page");
   let sCss = aArg.get (1).map (|sCss| std::fs::read_to_string (sCss).expect ("read css")).unwrap_or_default ();

   print! ("{}", html_panel::html::Html_To_Rml (&String::from_utf8_lossy (&aHtml), &sCss));
}
