use super::query::{ManagerQuery, Output, Plan, valid_search};
use std::path::Path;

pub(super) fn capabilities(manager:&str)->Vec<&'static str> {
    match manager {
        "winget"|"msstore" => vec!["version"],
        // Scoop's script wrappers need a separately verified execution path.
        "scoop" => vec![],
        "chocolatey"|"aur" => vec!["version"],
        "homebrew"|"flatpak"|"snap"|"apt"|"dnf"|"pacman"|"macports" => vec!["version","installed"],
        _=>vec![],
    }.into_iter().chain(match manager {
        "apt"|"pacman"|"macports"|"snap"|"chocolatey" => Some("updates"),
        _=>None,
    }).chain(match manager {
        "chocolatey"|"apt"|"pacman" => Some("search"),
        _=>None,
    }).collect()
}

fn plan(executable:&'static str,args:&[&str],output:Output,source:Option<&'static str>,scope:Option<&'static str>)->Plan{
    Plan{executable,args:args.iter().map(|arg|(*arg).into()).collect(),output,source,scope}
}

pub(super) fn plans(manager:&str,primary:&Path,request:&ManagerQuery)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable=match manager {
        "winget"|"msstore"=>"winget.exe",
        "chocolatey"=>"choco.exe",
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
            "chocolatey"=>return Err("Chocolatey installed-list requires native major-version detection before execution.".into()),
            "homebrew"=>vec![plan("brew",&["list","--formula","--versions"],Output::Brew("formula"),Some("formula"),Some("prefix")),plan("brew",&["list","--cask","--versions"],Output::Brew("cask"),Some("cask"),Some("prefix"))],
            "flatpak"=>vec![plan("flatpak",&["list","--app","--columns=application,version,origin,installation"],Output::Flatpak,None,None)],
            "snap"=>vec![plan("snap",&["list","--color=never","--unicode=never"],Output::Snap,Some("snap"),Some("system"))],
            "apt"=>vec![plan("dpkg-query",&["-W","-f=${binary:Package}\t${Version}\t${db:Status-Abbrev}\n"],Output::AptInstalled,Some("apt"),Some("system"))],
            "dnf"=>vec![plan("rpm",&["-qa","--qf","%{NAME}.%{ARCH}\t%{VERSION}-%{RELEASE}\n"],Output::Tabs,Some("rpm"),Some("system"))],
            "pacman"=>vec![plan("pacman",&["-Qn"],Output::Words,Some("pacman"),Some("system"))],
            // Foreign pacman packages are not necessarily AUR packages. Do not assign AUR ownership.
            "aur"=>return Err("Cannot establish AUR ownership from the foreign-package list.".into()),
            "macports"=>vec![plan("port",&["-q","installed","active"],Output::Macports,Some("macports"),Some("prefix"))],
            _=>return Err("Installed-package enumeration is not implemented for this manager.".into()),
        },
        ManagerQuery::Updates=>match manager {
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
        let p=plans("apt",Path::new("apt-get"),&ManagerQuery::Search{query:"libstdc++".into()}).unwrap();
        assert_eq!(p[0].args,["search","--names-only","libstdc\\+\\+"]);
        assert!(plans("apt",Path::new("apt-get"),&ManagerQuery::Search{query:"--help".into()}).is_err());
    }
    #[test] fn no_misleading_aur_ownership_or_winget_table(){
        assert!(plans("aur",Path::new("yay"),&ManagerQuery::Installed).is_err());
        assert!(plans("winget",Path::new("winget.exe"),&ManagerQuery::Installed).is_err());
    }
}
