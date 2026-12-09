use super::query::{ManagerQuery, Output, Plan, valid_search};
use std::path::Path;

pub(super) fn capabilities(manager:&str)->Vec<&'static str> {
    match manager {
        "winget"|"msstore" => vec!["version","installed","updates","search"],
        "scoop"|"chocolatey" => vec!["version","installed"],
        "aur" => vec!["version"],
        "homebrew"|"flatpak"|"snap"|"apt"|"dnf"|"pacman"|"macports" => vec!["version","installed"],
        _=>vec![],
    }.into_iter().chain(match manager {
        "apt"|"pacman"|"macports"|"snap"|"chocolatey"|"homebrew"|"flatpak"|"dnf" => Some("updates"),
        _=>None,
    }).chain(match manager {
        "chocolatey"|"apt"|"pacman" => Some("search"),
        _=>None,
    }).collect()
}

fn plan(executable:&'static str,args:&[&str],output:Output,source:Option<&'static str>,scope:Option<&'static str>)->Plan{
    Plan{executable,args:args.iter().map(|arg|(*arg).into()).collect(),output,source,scope}
}

pub(super) fn plans(manager:&str,primary:&Path,request:&ManagerQuery, major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable=match manager {
        "winget"|"msstore"=>"winget.exe",
        "chocolatey"=>"choco.exe",
        "scoop" if primary_name=="scoop.ps1"=>"scoop.ps1",
        "scoop"=>"scoop.exe",
        "homebrew"=>"brew",
        "flatpak"=>"flatpak",
        "snap"=>"snap",
        "apt"=>"apt-get",
        "dnf" if primary_name=="dnf5"=>"dnf5",
        "dnf"=>"dnf",
        "pacman"=>"pacman",
        "aur" if primary_name=="paru"=>"paru",
        "aur"=>"yay",
        "macports"=>"port",
        _=>return Err("No verified executable query path is implemented for this manager.".into()),
    };
    let p=match request {
        ManagerQuery::Version => {
            let arg=match manager {"macports"=>"version","snap"=>"version",_=>"--version"};
            vec![plan(executable,&[arg],Output::Version,None,None)]
        },
        ManagerQuery::Installed => match manager {
            "winget"|"msstore"=>["user","machine"].iter().map(|scope|plan("winget.exe",&["list","--source",if manager=="winget"{"winget"}else{"msstore"},"--scope",scope,"--disable-interactivity"],Output::Winget,Some(if manager=="winget"{"winget"}else{"msstore"}),Some(*scope))).collect(),
            "scoop"=>vec![plan(executable,&["export"],Output::Scoop, None,None)],
            "chocolatey" => {
                let args=match major {Some(1)=>vec!["list","--local-only","--limit-output","--no-progress"],Some(2)=>vec!["list","--limit-output","--no-progress"],_=>return Err("Unsupported Chocolatey major version.".into())};
                vec![plan(executable,&args,Output::Pipe,Some("local"),Some("prefix"))]
            },
            "homebrew"=>vec![plan("brew",&["info","--json=v2","--installed"],Output::BrewInventory,None,Some("prefix"))],
            "flatpak"=>["user","system"].iter().map(|scope|plan("flatpak",&["list","--app",if *scope=="user"{"--user"}else{"--system"},"--columns=ref:f,version:f,origin:f"],Output::Flatpak,None,Some(*scope))).collect(),
            "snap"=>vec![plan("snap",&["list","--color=never","--unicode=never"],Output::Snap,Some("snap"),Some("system"))],
            "apt"=>vec![plan("dpkg-query",&["-W","-f=${Package}:${Architecture}\t${Version}\t${db:Status-Abbrev}\n"],Output::AptInstalled,Some("apt"),Some("system"))],
            "dnf"=>vec![plan("rpm",&["-qa","--qf","%{NAME}.%{ARCH}\t%{EPOCHNUM}:%{VERSION}-%{RELEASE}\n"],Output::Tabs,Some("rpm"),Some("system"))],
            "pacman"=>vec![plan("pacman",&["-Qn"],Output::Words,Some("pacman"),Some("system"))],
            // Foreign pacman packages are not necessarily AUR packages. Do not assign AUR ownership.
            "aur"=>return Err("Cannot establish AUR ownership from the foreign-package list.".into()),
            "macports"=>vec![plan("port",&["-q","installed","active"],Output::Macports,Some("macports"),Some("prefix"))],
            _=>return Err("Installed-package enumeration is not implemented for this manager.".into()),
        },
        ManagerQuery::Updates=>match manager {
            "winget"|"msstore"=>["user","machine"].iter().map(|scope|plan("winget.exe",&["list","--upgrade-available","--source",if manager=="winget"{"winget"}else{"msstore"},"--scope",scope,"--disable-interactivity"],Output::WingetUpdates,Some(if manager=="winget"{"winget"}else{"msstore"}),Some(*scope))).collect(),
            "homebrew"=>vec![plan("brew",&["info","--json=v2","--installed"],Output::BrewUpdates,None,Some("prefix"))],
            "flatpak"=>["user","system"].iter().map(|scope|plan("flatpak",&["remote-ls","--updates","--app",if *scope=="user"{"--user"}else{"--system"},"--columns=ref:f,version:f,origin:f"],Output::Flatpak,None,Some(*scope))).collect(),
            "dnf"=>vec![plan(executable,&["--cacheonly","repoquery","--upgrades","--queryformat","%{name}.%{arch}\t%{evr}"],Output::Tabs,Some("rpm"),Some("system"))],
            "apt"=>vec![plan("apt",&["list","--upgradable"],Output::AptUpdates,Some("apt"),Some("system"))],
            "pacman"=>vec![plan("pacman",&["-Qu","--color","never"],Output::ArrowUpdates,Some("pacman"),Some("system"))],
            "macports"=>vec![plan("port",&["-q","outdated"],Output::ArrowUpdates,Some("macports"),Some("prefix"))],
            "snap"=>vec![plan("snap",&["refresh","--list"],Output::Snap,Some("snap"),Some("system"))],
            "chocolatey"=>vec![plan("choco.exe",&["outdated","--limit-output","--no-progress"],Output::ChocolateyUpdates,Some("local"),Some("prefix"))],
            _=>return Err("Update enumeration is not implemented for this manager.".into()),
        },
        ManagerQuery::Search{query}=>{
            if !valid_search(query){return Err("Enter a package name of up to 128 ASCII letters, numbers, spaces or ._+-.".into());}
            match manager {
                "winget"|"msstore"=>vec![plan("winget.exe",&["search","--query",query,"--source",if manager=="winget"{"winget"}else{"msstore"},"--disable-interactivity"],Output::Winget,Some(if manager=="winget"{"winget"}else{"msstore"}),None)],
                "chocolatey"=>vec![plan("choco.exe",&["search",query,"--limit-output","--no-progress"],Output::Pipe,None,None)],
                "apt"=>{
                    let pattern=query.replace('.',"\\.").replace('+',"\\+");
                    vec![plan("apt-cache",&["search","--names-only",&pattern],Output::AptSearch,Some("apt"),Some("system"))]
                },
                "pacman"=>{
                    let pattern=query.replace('.',"\\.").replace('+',"\\+");
                    vec![plan("pacman",&["-Ss","--color","never",&pattern],Output::PacmanSearch,None,Some("system"))]
                },
                _=>return Err("Package search is not implemented for this manager.".into()),
            }
        }
    };
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn search_is_structured_and_regex_literal(){
        let p=plans("apt",Path::new("apt-get"),&ManagerQuery::Search{query:"libstdc++".into()},None).unwrap();
        assert_eq!(p[0].args,["search","--names-only","libstdc\\+\\+"]);
        assert!(plans("apt",Path::new("apt-get"),&ManagerQuery::Search{query:"--help".into()},None).is_err());
    }
    #[test] fn no_misleading_aur_ownership_and_scoped_winget(){
        assert!(plans("aur",Path::new("yay"),&ManagerQuery::Installed,None).is_err());
        let plans=plans("winget",Path::new("winget.exe"),&ManagerQuery::Installed,None).unwrap();
        assert_eq!(plans.len(),2);
        assert_eq!(plans[0].scope,Some("user")); assert_eq!(plans[1].scope,Some("machine"));
    }
}
