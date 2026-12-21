//! O índice do Windows Search (o "Spotlight" do Windows) por ADO, como no C++ (lá pelo #import do msado15.dll; aqui pela
//! automação, IDispatch, do mesmo ADODB.Connection). Usado pelo Finder (busca, "Buscar por") e pelo Spotlight do Shell.
use windows::core::*;
use windows::Win32::Foundation::E_NOINTERFACE;
use windows::Win32::System::Com::*;

fn disp(o: &IDispatch, nome: &str, args: &[VARIANT], flags: DISPATCH_FLAGS) -> Result<VARIANT> {
    unsafe {
        let n = HSTRING::from(nome);
        let nomes = [PCWSTR(n.as_ptr())];
        let mut id = 0i32;
        o.GetIDsOfNames(&GUID::zeroed(), nomes.as_ptr(), 1, 0x0800, &mut id)?;
        // os argumentos vão de trás para frente
        let mut a: Vec<VARIANT> = args.iter().rev().cloned().collect();
        let dp = DISPPARAMS { rgvarg: a.as_mut_ptr(), rgdispidNamedArgs: std::ptr::null_mut(), cArgs: a.len() as u32, cNamedArgs: 0 };
        let mut r = VARIANT::default();
        o.Invoke(id, &GUID::zeroed(), 0x0800, flags, &dp, Some(&mut r), None, None)?;
        Ok(r)
    }
}
fn call(o: &IDispatch, nome: &str, args: &[VARIANT]) -> Result<VARIANT> {
    disp(o, nome, args, DISPATCH_METHOD | DISPATCH_PROPERTYGET)
}
/// o objeto que o ADO devolve (VT_DISPATCH; o TryFrom do windows-core só aceita VT_UNKNOWN)
fn obj(v: &VARIANT) -> Result<IDispatch> {
    unsafe {
        let raw = v.as_raw();
        let vt = raw.Anonymous.Anonymous.vt;
        if vt == 9 || vt == 13 {
            let p = raw.Anonymous.Anonymous.Anonymous.pdispVal;
            if let Some(u) = IUnknown::from_raw_borrowed(&p) {
                return u.cast();
            }
        }
        Err(Error::from(E_NOINTERFACE))
    }
}
/// Roda a consulta SQL no SystemIndex e entrega o caminho de cada resultado (System.ItemUrl "file:C:/..." vira
/// "C:\..."), até `on_path` pedir para parar. Erro: o índice não respondeu (serviço parado, sem o provedor).
pub fn consulta(sql: &str, on_path: &mut dyn FnMut(&str) -> bool) -> Result<i32> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let clsid = CLSIDFromProgID(w!("ADODB.Connection"))?;
        let con: IDispatch = CoCreateInstance(&clsid, None, CLSCTX_INPROC_SERVER)?;
        call(&con, "Open", &[VARIANT::from("Provider=Search.CollatorDSO;Extended Properties='Application=Windows';"), VARIANT::from(""), VARIANT::from(""), VARIANT::from(-1i32)])?;
        let rs = obj(&call(&con, "Execute", &[VARIANT::from(sql)])?)?;
        let mut n = 0;
        while !bool::try_from(&call(&rs, "EOF", &[])?)? {
            let fields = obj(&call(&rs, "Fields", &[])?)?;
            let item = obj(&call(&fields, "Item", &[VARIANT::from(0i32)])?)?;
            if let Ok(b) = BSTR::try_from(&call(&item, "Value", &[])?) {
                if let Some(p) = b.to_string().strip_prefix("file:") {
                    n += 1;
                    if !on_path(&p.replace('/', "\\")) {
                        break;
                    }
                }
            }
            call(&rs, "MoveNext", &[])?;
        }
        let _ = call(&rs, "Close", &[]);
        let _ = call(&con, "Close", &[]);
        Ok(n)
    }
}
/// aspas simples dobradas; curingas do LIKE escapados entre colchetes
pub fn like_escape(q: &str) -> String {
    let mut o = String::new();
    for c in q.chars() {
        match c {
            '\'' => o += "''",
            '%' | '_' | '[' => {
                o.push('[');
                o.push(c);
                o.push(']');
            }
            _ => o.push(c),
        }
    }
    o
}
